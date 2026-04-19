# Active assignments

One line per worker: `worker-N → <task-title> (since YYYY-MM-DD HH:MMZ)`.
Empty block means the worker is idle and the Orchestrator may pick them up.

- worker-1 → M0-8 Toolchain bump 1.88 → 1.94 (since 2026-04-19 22:30Z) — branch `recall/toolchain-bump-194`
- worker-2 → **idle** (M4-2b cascades after M0-8 + M1-3b)
- worker-3 → **idle** (just shipped M1-4; next task M1-5 Consumer S3+DDB wiring cascades after M0-8 unblocks `opendata-ingest`)
