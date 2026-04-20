# Active assignments

One line per worker: `worker-N → <task-title> (since YYYY-MM-DD HH:MMZ)`.
Empty block means the worker is idle and the Orchestrator may pick them up.

- worker-1 → M1-6 `recall push` subcommand (since 2026-04-20 08:00Z) — branch `recall/cli-push`
- worker-2 → M4-2b `POST /v1/issues` full wiring → `Ingestor::ingest` (since 2026-04-20 08:00Z) — branch `recall/ingestion-issues-real`
- worker-3 → M2-3 Consumer wires embedder + opendata-vector upsert (since 2026-04-20 08:00Z) — branch `recall/consumer-embed-vector`
