# Active assignments

One line per worker: `worker-N → <task-title> (since YYYY-MM-DD HH:MMZ)`.
Empty block means the worker is idle and the Orchestrator may pick them up.

- worker-1 → M3-2 Query Service semantic branch (since 2026-04-20 09:00Z) — branch `recall/query-semantic-branch`
- worker-2 → M2-4 `commit_to_sessions` GSI + per-commit DDB fan-out (since 2026-04-20 09:00Z) — branch `recall/consumer-commit-gsi`
- worker-3 → M4-3 Wire poller → ingestion-service (since 2026-04-20 09:00Z) — branch `recall/poller-ingestion-sink`
