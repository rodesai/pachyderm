# Initial prompt

## Task M1-3: `POST /v1/sessions` → `Ingestor::ingest` wiring

Worker-1 on branch `recall/ingestion-sessions-wiring`. `main` tip `a2ec5d2`.

Largest remaining backend task on Phase 1's critical path — downstream
M1-4/M2-3/M3-2/M4-2b all wait on this trait + handler wiring.

Deliverables: workspace git dep on `opendata-ingest` against `main`,
`SessionIngestRequest` type (tarball body + `X-Recall-Session-Id` header,
64 MiB cap, gzip/ustar magic detection), `RecallIngestor` trait with
`MockIngestor` + future `OpendataIngestor` impls, `IngestorState` plumbing,
handler returning 202 with `{status, document_id, session_id}` JSON,
main.rs env-var startup with `RECALL_INGESTION_REPO_DEFAULT`, 7 named
integration tests + unit tests for tarball magic detection.

Do NOT wire `/v1/issues` (M4-2b). Do NOT pin opendata-ingest to a SHA.
Do NOT touch cli/, crates/, query-service/, issue-poller/, schemas/,
compose/, .github/ (state/blocked.md is a sanctioned exception for
structural blockers).
