# Reviewer tick-002 — wave-2 drain

Drain `state/review-queue.md` top-to-bottom for three branches queued by
Orchestrator tick-002:

1. `recall/schema-validator-crate` @ `b1a6438` — **M0-2** JSON Schema
   validator + ULID helper crate (owner: worker-1).
2. `recall/ci-vector-tolerance` @ `70a37c6` — **M1-1a** CI compose-smoke
   tolerance for unpublished `opendata-vector` image (owner: worker-2).
3. `recall/ingestion-service-skeleton` @ `8970172` — **M1-2**
   ingestion-service skeleton (axum, `/healthz`, bearer-auth middleware,
   owner: worker-3).

For each branch: inspect diff; on the Rust branches (M0-2, M1-2) run
`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace` from a temp worktree (the worker worktrees are
locked); on M1-1a eyeball the YAML diff and verify the wait-loop gates
only minio/dynamodb.

Per EXECUTION.md §5: check task fit, conventions (given/when/then,
`should_*`, `thiserror` / `anyhow`, no `println!` in libs, no speculative
abstractions), code quality, security (constant-time compare and
401-handling on M1-2's auth middleware), scope fence (no infra/ /
deploy.yml / Pulumi / AWS SDK), session artifacts present and valid.

**Known issue:** the Orchestrator's briefs to workers 2 and 3 contained
27-char session_ids that fail the newly-landed `schemas/session.v1.json`
ULID pattern (pattern requires exactly 26 Crockford chars). Worker-1
self-corrected; workers 2 and 3 followed the literal brief. Decide per
branch: approve-with-note (Orchestrator fixes via rename on merge),
request-changes (cost a full tick), or reject. Default guidance:
approve-with-note is likely right given root cause is an Orchestrator
typo; document the rename plan in the review-queue note and add a durable
`decisions.md` entry.

Update `state/review-queue.md` (move approved entries into an
`## Approved (ready to merge)` section), append to `state/decisions.md` if
warranted, write the four reviewer session-artifact files, commit to
`main` with message
`recall: reviewer tick 002 — review wave-2 (M0-2/M1-1a/M1-2)`. Do NOT
merge. Do NOT touch worker branches. Do NOT touch `state/roadmap.md`.

Session ID: `01JS6HRVRE2RKP0MQXY3BV5F6A` (26 chars, verified).
