# Initial prompt — Worker-3, M1-2

Role: Worker-3 on the Recall Phase 1 RLM loop.

Task: **M1-2 — Ingestion Service skeleton.**

Branch `recall/ingestion-service-skeleton` from `main` @ `7030ade`.

Deliverables (skeleton only — M1-3 fills the `/v1/sessions` handler body):

1. New `ingestion-service` binary+lib crate with deps axum 0.7, tower 0.5,
   tower-http 0.5, hyper 1, subtle 2.5 (promote to workspace deps).
2. Update root `Cargo.toml` workspace members + `[workspace.dependencies]`.
3. `main.rs`: tiny — tracing init, bind `0.0.0.0:${RECALL_INGESTION_PORT:-8080}`,
   serve via `axum::serve`. `anyhow::Result`.
4. `lib.rs`: `router()` composing `GET /healthz` (no auth), `POST /v1/sessions`
   behind the auth middleware, TraceLayer outer.
5. `auth.rs`: small axum middleware — reject missing/malformed/mismatched
   `Authorization: Bearer <secret>` with 401 + `{"error":"unauthorized"}`.
   Constant-time cmp via `subtle`. `AuthState` exported; `State` extractor.
6. `routes.rs`: `healthz` and `sessions_stub` (501 with
   `{"status":"not_implemented","task":"M1-3"}`).
7. Integration tests in `tests/api.rs` using `axum-test` with `should_*`
   names covering 200, 401 missing/wrong/malformed, 501 with valid auth.
8. Session artifact `.agent-sessions/01JS6H7WRKR3E4QPRSKNZA5G1H/`
   (brief originally specified 27 chars; truncated at merge time per the
   ULID policy in `state/decisions.md`).

Do NOT wire `opendata-ingest::Ingestor` (M1-3). Do NOT add `tower-http::auth`.

Branch from `main` @ `7030ade`. Commit with the required message and
Co-Authored-By trailer. Stamp the first SHA into metadata in a second
commit. Do NOT push or open a PR.
