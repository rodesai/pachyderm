# Worker-3 log — M1-2 Ingestion Service skeleton

## Session setup

- Worktree started on a stale branch without the scaffolding. Fetched
  origin, branched `recall/ingestion-service-skeleton` from `7030ade`
  (main tip per task brief). That pulled in `Cargo.toml`, `schemas/`,
  `compose/`, `CLAUDE.md`, `rust-toolchain.toml` (1.82.0), and the prior
  session artifacts.
- Read `CLAUDE.md`, `PLAN.md` §3.4, `compose/.env.example`, and the
  session-schema JSON before writing any code.

## Scaffolding

- Added `ingestion-service` to `[workspace.members]`. Promoted `axum =
  "0.7"`, `tower = "0.5"`, `tower-http = { version = "0.5", features =
  ["trace"] }`, `hyper = "1"`, and `subtle = "2.5"` to
  `[workspace.dependencies]`.
- New crate uses `edition.workspace = true`, `[lints] workspace = true`,
  `[[bin]]` + `[lib]` pointing at `src/main.rs` / `src/lib.rs`. All deps
  except `axum-test` pulled through `{ workspace = true }`.

## Implementation

- `main.rs`: `#[tokio::main]`, tracing-subscriber with EnvFilter, reads
  `RECALL_INGESTION_AUTH_SECRET` (fails with `anyhow::Context` if unset),
  reads `RECALL_INGESTION_PORT` (defaults 8080), binds a `TcpListener`,
  `axum::serve`.
- `lib.rs`: `router()` reads the env secret and calls
  `router_with_state(AuthState::new(secret))`. Protected `/v1/*` router
  uses `route_layer(middleware::from_fn_with_state(state.clone(),
  auth::require_bearer))` then `.with_state(state)`. `/healthz` lives on
  the outer router so it bypasses the middleware. TraceLayer wraps the
  merged router.
- `auth.rs`: `AuthState { secret: String }` with `#[allow(clippy::
  module_name_repetitions)]` (clippy::pedantic flags the name otherwise,
  but `AuthState` reads cleanest from the handler side). `require_bearer`
  takes `State<AuthState>`, `Request`, `Next`; early-returns 401 with
  `{"error":"unauthorized"}` on header absence, non-UTF-8, non-`Bearer `
  prefix, or mismatched token. `subtle::ConstantTimeEq` for the compare.
- `routes.rs`: `healthz` returns `"ok"` (axum infers `text/plain`),
  `sessions_stub` returns `(StatusCode::NOT_IMPLEMENTED, Json(...))`.

## Compile loop

1. First `cargo check` failed because axum 0.7's `Next` is non-generic —
   replaced `Next<B>`/`Request<B>` with `Next`/`Request` (the latter is
   the `Request<Body>` alias re-exported from `axum::extract`).
2. `axum-test = "17"` pulled `time-core 0.1.8`, `reserve-port 2.4.0`, and
   `icu_*` 2.2.0 — all of which require edition2024 / rustc 1.83+.
   `rust-toolchain.toml` pins 1.82.0. Worked around by pinning via
   `cargo update --precise`:
   - `time@0.3.37`
   - `reserve-port@2.2.0`
   - `idna_adapter@1.2.0` (drops `icu_*` 2.x)
3. Even then axum-test 17 wants axum 0.8, producing
   `Router: IntoTransportLayer` mismatches in tests. Downgraded the
   dev-dep to `axum-test = "16"` (16.4.1), the 0.7-compatible branch,
   and documented the reason inline.

## Clippy pass

- `-D warnings` with `clippy::pedantic` turned up:
  - `module_name_repetitions` on `AuthState` — silenced with a targeted
    `#[allow]`.
  - `double_must_use` on `router()` / `router_with_state()` because
    `axum::Router` is already `#[must_use]`. Removed the redundant
    `#[must_use]`.

## Tests

- `tests/api.rs`:
  - `should_return_200_on_healthz_without_auth`
  - `should_return_401_on_protected_route_with_missing_auth`
  - `should_return_401_on_protected_route_with_wrong_secret`
  - `should_return_401_on_malformed_auth_header` (`Authorization: x`)
  - `should_return_501_on_sessions_stub_with_valid_auth`
- Router built via `router_with_state(AuthState::new("test-secret"))` —
  zero reliance on process env.
- All 5 pass in ~0.00s.

## Manual smoke

- `cargo build -p ingestion-service --release`, then
  `RECALL_INGESTION_AUTH_SECRET=smoke-secret RECALL_INGESTION_PORT=18080`
  run the binary.
  - `curl /healthz` → `200 OK`, body `ok`.
  - `curl -X POST /v1/sessions` → `401`, body
    `{"error":"unauthorized"}`.
  - `curl -X POST -H "Authorization: Bearer smoke-secret"
    /v1/sessions` → `501`, body
    `{"status":"not_implemented","task":"M1-3"}`.
- One cosmetic note: `TraceLayer` logs the 501 response at ERROR level
  because its default classifier treats 5xx as failure. Acceptable for
  the skeleton; M1-3 will return 2xx on the real handler.

## Commits

- Commit 1: `recall[M1-2]: ingestion-service skeleton (axum, /healthz,
  auth middleware)` with Co-Authored-By trailer.
- Commit 2: stamps commit-1's short SHA into
  `.agent-sessions/.../metadata.json` `commit_shas`.

## Scope fence

- No `infra/`, no `deploy.yml`, no Pulumi, no AWS SDK deps.
- `compose/.env.example` untouched.
- No opendata-ingest wiring (M1-3).

## Heads-up for the reviewer / orchestrator

- The `session_id` the task specified (`01JS6H7WRKR3E4QPRSKNZA5G1H2`) was
  27 characters and failed the v1 ULID pattern `^[0-9A-HJKMNP-TV-Z]{26}$`.
  Worker kept the literal and flagged it; Reviewer approved-with-note;
  Orchestrator truncated to 26 chars (`01JS6H7WRKR3E4QPRSKNZA5G1H`) at
  merge time per the `state/decisions.md` ULID policy.
