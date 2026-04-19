# Open blockers

Append entries as `[YYYY-MM-DD] <role> <session-id>: <blocker>`.
Orchestrator clears entries once resolved.

- [2026-04-19] **worker-1** 01JSC1W1RCHWATKPBQMPRNVF0B (M1-3): upstream `opendata-ingest` crate declares `edition = "2024"` (via workspace inheritance from `opendata-oss/opendata`'s root `Cargo.toml`). The `edition2024` Cargo feature is not stabilized until **Rust 1.85**; our `rust-toolchain.toml` pins **1.82.0**. Concrete failure on `cargo fetch`:
  ```
  feature `edition2024` is required
    The package requires the Cargo feature called `edition2024`, but that feature
    is not stabilized in this version of Cargo (1.82.0 (8f40fc59f 2024-08-21)).
  ```
  Same failure surfaces from transitive deps of `reqwest` 0.12 (already-pinned workaround comment in root `Cargo.toml` confirms this is a known pattern). **Partial delivery** (this branch): `RecallIngestor` trait + `MockIngestor` + `IngestorState` + `/v1/sessions` handler + full test suite all land behind the trait. The `opendata-ingest` workspace dep IS declared (per the unblock decision) but is NOT yet consumed by `ingestion-service` — see the leading comment in `ingestion-service/Cargo.toml`. **Decision owed to Orchestrator:** bump `rust-toolchain.toml` to ≥ 1.85 (preferred, also unblocks `reqwest` 0.12), or pin upstream to a pre-edition2024 SHA (contradicts the "track main" decision), or vendor a stripped-down shim (contradicts the "no vendor" decision). Once the toolchain bump lands, M1-3 follow-up: add one file `ingestion-service/src/opendata_ingestor.rs` wiring `opendata_ingest::Ingestor` behind the existing trait, swap `MockIngestor` for it in `lib.rs::router`, done.

## Resolved

- [2026-04-19] **RESOLVED** — M1-3 upstream `opendata-ingest` publish status. Human chose option (c): add as a git dep against the `main` branch of `opendata-oss/opendata`. See `state/decisions.md` entry.
