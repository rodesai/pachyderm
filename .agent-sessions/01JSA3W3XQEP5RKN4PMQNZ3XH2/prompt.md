# Prompt — M4-2a worker-3 (wave 5)

## Task M4-2a: `POST /v1/issues` endpoint skeleton (stub)

Parent: orchestrator tick 005 (`01JSA0RCHW5TKP1QMPR6BV2AYZ`).
Main tip at dispatch: `652392d`.
Assigned branch: `recall/ingestion-issues-stub`.

Parallel to M1-2's `POST /v1/sessions` stub. Ship endpoint wiring +
typed validated request/response + 501 `{"status":"not_implemented",
"task":"M4-2b"}`. M4-2b (blocked on M1-3) fills in `Ingestor::ingest`
wiring later.

### Deliverables
1. `issues_stub` handler in `routes.rs`.
2. New `types.rs` with `IssueIngestRequest` mirroring the M4-1
   poller's normalized shape (`PLAN.md` §3.3), plus `IssueState` enum
   and `ValidationError` via `thiserror`.
3. Wire `POST /v1/issues` into protected router in `lib.rs`.
4. Nine new `should_*` integration tests in `tests/api.rs`.
5. Add `time = { workspace = true }` to ingestion-service Cargo.toml.
6. Session artifact at `.agent-sessions/01JSA3W3XQEP5RKN4PMQNZ3XH2/`
   (four files, validated via `recall_schema`).

### Don't
- Implement M4-2b or M1-3.
- Touch files outside ingestion-service/ (+ Cargo.lock).
- Push or open a PR.
