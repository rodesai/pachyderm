# Log

## 2026-04-19T21:20:14Z

Read CLAUDE.md + PLAN.md §3.4 + §3.1 + state/decisions.md. Confirmed  shape by cloning opendata-oss/opendata upstream.

## 2026-04-19T21:20:34Z

Branched recall/ingestion-sessions-wiring from main (a2ec5d2). Added `opendata-ingest = { git = "https://github.com/opendata-oss/opendata.git", branch = "main" }` to workspace deps per decisions.md. Initial `cargo fetch` failed: upstream's root `Cargo.toml` sets `edition = "2024"` which all member crates (including `opendata-ingest`) inherit, and our pinned Rust 1.82.0 toolchain does not stabilize the `edition2024` Cargo feature (needs Rust 1.85+). Same pattern is documented in the existing `reqwest 0.11 vs 0.12` comment in root Cargo.toml.


## 2026-04-19T21:21:22Z

Decision: STOP per task brief's "structural issues need a human decision → blocker" instruction, BUT still ship the maximum structurally useful partial delivery — the `RecallIngestor` trait + `MockIngestor` + handler + full test suite all land behind the trait, so the concrete `OpendataIngestor` wrapper is a one-file drop-in once the toolchain bump lifts. This unblocks M4-2b trivially (same `IngestorState` plumbing already in place) and gives M1-4 Consumer a clear trait-based pattern to mirror. The workspace dep for `opendata-ingest` IS declared per decisions.md, but `ingestion-service` does not consume it yet (leading-comment explains why). Appended a blocker to `state/blocked.md` documenting the concrete error and the three resolution options (toolchain bump / pin SHA / vendor).


## 2026-04-19T21:21:22Z

Implemented: (1) `types::SessionIngestRequest` with 64 MiB cap, gzip/ustar magic detection via `looks_like_tarball`, ULID validation via `recall_schema::parse_ulid`, `SessionValidationError` enum with `MissingSessionId`/`MalformedSessionId`/`NotATarball`/`BodyTooLarge` variants. (2) New `ingestor` module: `RecallIngestor` trait (single method `ingest_session(Bytes, SessionMetadata) -> Result<String, IngestError>`), `SessionMetadata` struct, `MockIngestor` with `.fail_with()` configurator and `.calls()` accessor. (3) New `sessions` module: `IngestorState { auth, ingestor, repo_default }`, `ingest_session` handler that mints a fresh ULID via `recall_schema::new_ulid` for `document_id`, returns 202 `{status, document_id, session_id}` JSON on success or a generic 500 `{error: ingest_failed}` that logs internal errors via `tracing::error!` without leaking them. (4) `lib.rs`: switched protected router state to `IngestorState`, raised `DefaultBodyLimit` for `/v1/sessions` to 64 MiB + 4 KiB so our handler's 413 JSON body beats axum's bare cutoff. (5) `main.rs`: requires `RECALL_INGESTION_REPO_DEFAULT` env var, logs a warn-level notice that we're running with `MockIngestor` until edition2024 unblocks.


## 2026-04-19T21:21:22Z

Tests: 7 new integration tests landed per the brief (`should_accept_valid_tarball_session_and_return_202`, `should_return_400_on_missing_session_id_header`, `should_return_400_on_malformed_session_id_header`, `should_return_400_on_non_tarball_body`, `should_return_413_on_body_over_64_mib`, `should_return_401_on_ingest_without_auth`, `should_return_500_when_ingestor_fails`) — all 7 use `MockIngestor` via the `Arc<dyn RecallIngestor>` seam. Added 5 inline unit tests in `types.rs` (gzip accept, ustar accept, non-tarball reject, malformed ULID reject, body-over-cap reject, `looks_like_tarball` magic-byte matrix) and 2 in `ingestor.rs` (mock records calls, mock returns configured Err). Removed the obsolete `should_return_501_on_sessions_stub_with_valid_auth` test and `routes::sessions_stub` dead code. Existing `/v1/issues` stub + its 10 tests are untouched — M4-2b is explicitly NOT in scope per the brief.


## 2026-04-19T21:21:22Z

Green: `cargo fmt` clean, `cargo clippy --offline --workspace --all-targets -- -D warnings` clean, `cargo test --offline --workspace` green (161 tests pass; ingestion-service alone contributes 20 integration + 15 lib unit = 35). Skipped the manual smoke curl since `opendata-ingest` doesn't resolve; the integration tests exercise the same request path against `MockIngestor`.

