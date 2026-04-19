# Active assignments

One line per worker: `worker-N → <task-title> (since YYYY-MM-DD HH:MMZ)`.
Empty block means the worker is idle and the Orchestrator may pick them up.

- worker-1 → M1-3 Ingestion Service `POST /v1/sessions` → `Ingestor::ingest` wiring (since 2026-04-19 20:50Z) — branch `recall/ingestion-sessions-wiring`
- worker-2 → **idle** (will pick up M4-2b once M1-3 merges — same Ingestor::ingest wiring for the issues endpoint)
- worker-3 → **idle** (will pick up M1-4 once M1-3 merges — Consumer skeleton)

Wave 10 intentionally serial on the M1 critical path: M1-3 lands
the `opendata-ingest` git dep + the session-tarball handler, which
then unblocks M4-2b (worker-2) and M1-4 (worker-3) to run in parallel
on top.
