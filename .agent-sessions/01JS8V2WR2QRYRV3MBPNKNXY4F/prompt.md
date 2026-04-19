# Prompt

## Worker-2 — M3-1: Query Service skeleton

Task: create a NEW binary crate `query-service` paralleling
`ingestion-service`. Scope is axum scaffolding, `POST /v1/context` request
and response types, a stub handler returning empty results, auth middleware
mirroring ingestion-service, `/healthz`, and tests.

Branch: `recall/query-service-skeleton` from `main` tip `a9cd4bc`. Future
tasks M3-2..M3-6 fill in the semantic + commit branches and merge/rerank.

## Resolved role

Worker executing a single scoped task from the wave-4 plan in
`EXECUTION.md`. Mirror the M1-2 ingestion-service pattern in
`ingestion-service/src/{main,lib,auth,routes}.rs`.
