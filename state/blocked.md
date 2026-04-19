# Open blockers

Append entries as `[YYYY-MM-DD] <role> <session-id>: <blocker>`.
Orchestrator clears entries once resolved.

(none)

## Resolved

- [2026-04-19] **RESOLVED** — M1-3 upstream `opendata-ingest` publish status. Human chose option (c): add as a git dep against the `main` branch of `opendata-oss/opendata`. See `state/decisions.md` entry.
- [2026-04-19] **RESOLVED** — M1-3 edition-2024 / Rust 1.85 toolchain blocker (worker-1 session `01JSC1W1RCHWATKPBQMPRNVF0B`). Resolved by M0-7 (commit `b5d234f`): toolchain bumped from 1.82.0 to 1.88.0. M1-3b (in `state/roadmap.md`) tracks the tiny follow-up to wire `opendata_ingest::Ingestor` behind the existing `RecallIngestor` trait seam.
