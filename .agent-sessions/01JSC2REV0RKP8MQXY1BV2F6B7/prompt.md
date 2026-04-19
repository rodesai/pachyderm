# Initial prompt

## Reviewer tick 010 — review M1-3 partial

Drain `state/review-queue.md`. Single entry: branch
`recall/ingestion-sessions-wiring` @ `d9258b5` (M1-3 **partial**, owner:
worker-1). Worker shipped `RecallIngestor` trait + `MockIngestor` +
`IngestorState` + `POST /v1/sessions` handler + 7 integration tests +
unit tests. Worker did NOT consume `opendata-ingest` — upstream needs
`edition = "2024"` (Rust 1.85+) and our toolchain pins 1.82. Worker
opened a fresh blocker entry.

Treat the partial as independently merge-worthy. Verify trait shape,
Mock leak status, tarball magic, body cap, error path. Do NOT decide
the toolchain question — Orchestrator surfaces that to the human.
Update `state/review-queue.md` per verdict; touch `decisions.md` only
if the partial-delivery pattern warrants a durable rule. Commit
`recall: reviewer tick 010 — review M1-3 partial`.
