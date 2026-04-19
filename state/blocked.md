# Open blockers

Append entries as `[YYYY-MM-DD] <role> <session-id>: <blocker>`.
Orchestrator clears entries once resolved.

(none)

## Resolved

- [2026-04-19] **RESOLVED** — M1-3 upstream `opendata-ingest` publish status. Human chose option (c): add as a git dep against the `main` branch of `opendata-oss/opendata`. See `state/decisions.md` entry.
- [2026-04-19] **RESOLVED** — M1-3 edition-2024 / Rust 1.85 toolchain blocker (worker-1 session `01JSC1W1RCHWATKPBQMPRNVF0B`). Resolved by M0-7 (commit `b5d234f` / merged `b197fb4`): toolchain bumped from 1.82.0 to 1.88.0. **Incomplete**: upstream also requires 1.91+ for duration_constructors — see entry below.
- [2026-04-19] **RESOLVED** — M1-3b `duration_constructors` blocker (worker-1 session `01JSCA1W1RCHWBRKNPMQRNTVF0`): `opendata-ingest@de7dbd9` required Rust ≥ 1.91 for `Duration::from_mins` / `from_hours`. Resolved by M0-8 (this commit): toolchain bumped from 1.88.0 to 1.94.0 (matching upstream's Dockerfile); workspace MSRV claim raised to 1.91. `cargo check -p opendata-ingest` now succeeds on the regenerated Cargo.lock. M1-3b can be re-taken to wire `opendata_ingest::Ingestor` behind the existing `RecallIngestor` trait seam.
