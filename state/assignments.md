# Active assignments

One line per worker: `worker-N → <task-title> (since YYYY-MM-DD HH:MMZ)`.
Empty block means the worker is idle and the Orchestrator may pick them up.

- worker-1 → M1-3b Wire real `opendata_ingest::Ingestor` behind `RecallIngestor` trait (since 2026-04-19 22:00Z) — branch `recall/ingestion-opendata-ingestor`
- worker-2 → **idle** (M4-2b cascades; waiting for M1-3b to merge because both touch `ingestion-service/src/lib.rs`)
- worker-3 → M1-4 Consumer skeleton: `Collector::next_batch` loop (since 2026-04-19 22:00Z) — branch `recall/consumer-skeleton`
