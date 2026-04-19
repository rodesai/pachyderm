# Active assignments

One line per worker: `worker-N → <task-title> (since YYYY-MM-DD HH:MMZ)`.
Empty block means the worker is idle and the Orchestrator may pick them up.

- worker-1 → M1-3b Wire `OpendataIngestor` behind `RecallIngestor` trait (re-take after M0-8 unblock) (since 2026-04-19 23:00Z) — branch `recall/ingestion-opendata-ingestor-2`
- worker-2 → **idle** (M4-2b cascades after M1-3b merges — both touch `ingestion-service/src/lib.rs`)
- worker-3 → M1-5 Consumer: raw → MinIO + `recall_sessions` DDB row (since 2026-04-19 23:00Z) — branch `recall/consumer-s3-ddb`
