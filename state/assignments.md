# Active assignments

One line per worker: `worker-N → <task-title> (since YYYY-MM-DD HH:MMZ)`.
Empty block means the worker is idle and the Orchestrator may pick them up.

- worker-1 → **idle**
- worker-2 → **idle**
- worker-3 → **idle**

Wave 17 is the Orchestrator's next-tick decision. Candidates now
unblocked:
- M1-7 Compose integration test (`recall push` round-trip to DDB row)
- M2-4 `commit_to_sessions` GSI + per-commit vector fan-out denorm
- M2-5 Exactly-once: `last_ingest_sequence` on `recall_sessions` restart
- M3-2 Query Service semantic branch
- M3-3 Query Service commit branch
- M3-5 Query Service secondary endpoints
- M4-3 Wire poller → ingestion
- M5-2 CLAUDE.md `recall query` additions (depends M3-6)
- M5-3 End-to-end dogfood smoke (depends M1-7 + M3-6)
