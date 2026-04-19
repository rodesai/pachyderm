# Open blockers

Append entries as `[YYYY-MM-DD] <role> <session-id>: <blocker>`.
Orchestrator clears entries once resolved.

- [2026-04-19] **worker-1** 01JSCA1W1RCHWBRKNPMQRNTVF0 (M1-3b): even after M0-7 (toolchain 1.82 → 1.88), `opendata-ingest@de7dbd9` fails to compile — its ingest/src/config.rs calls `Duration::from_mins(5)` / `from_mins(10)` and ingest/src/ingestor.rs calls `Duration::from_hours(24)`, gated behind the unstable `duration_constructors` / `duration_constructors_lite` features (stabilized in **Rust 1.91**). Upstream's own Dockerfile targets 1.94 (opendata-oss/opendata#408). Orchestrator scheduling **M0-8** (toolchain bump to 1.94) to resolve. After M0-8 merges, M1-3b becomes trivially completable (the wrapper design is captured in the worker's session summary at `.agent-sessions/01JSCA1W1RCHWBRKNPMQRNTVF0/summary.md` — no code landed on `recall/ingestion-opendata-ingestor`; branch carries only the session artifact).

## Resolved

- [2026-04-19] **RESOLVED** — M1-3 upstream `opendata-ingest` publish status. Human chose option (c): add as a git dep against the `main` branch of `opendata-oss/opendata`. See `state/decisions.md` entry.
- [2026-04-19] **RESOLVED** — M1-3 edition-2024 / Rust 1.85 toolchain blocker (worker-1 session `01JSC1W1RCHWATKPBQMPRNVF0B`). Resolved by M0-7 (commit `b5d234f` / merged `b197fb4`): toolchain bumped from 1.82.0 to 1.88.0. **Incomplete**: upstream also requires 1.91+ for duration_constructors — see open entry above.
