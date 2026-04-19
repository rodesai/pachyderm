# M1-4 — Consumer skeleton

You are **Worker-3**. Task **M1-4** on branch **`recall/consumer-skeleton`**. `main` tip is `77de2cc`.

Consumer is a **separate long-running binary** that pulls batches off the stateless-ingest manifest that `ingestion-service` populates, and will eventually (later milestones) write to S3 + embed + upsert DDB rows. **This PR is the skeleton only**: crate layout, env-driven configuration, the `Collector::next_batch()` polling loop, graceful shutdown, healthy structured logging. No S3, no DDB, no embedding — those are M1-5, M2-3, M2-4 respectively.

## Deliverables
1. `consumer/Cargo.toml` — new binary+lib crate `recall-consumer`.
2. Update root `Cargo.toml` — add `"consumer"` to workspace members; add `tokio-util = { version = "0.7", features = ["rt"] }` to workspace dependencies.
3. `consumer/src/main.rs` — init tracing, load `ConsumerConfig::from_env`, install SIGINT + SIGTERM handlers via `CancellationToken`, call `run_forever`.
4. `consumer/src/lib.rs` — module structure.
5. `consumer/src/config.rs` — `ConsumerConfig { s3_endpoint, s3_bucket_ingest, poll_interval_ms }` + `from_env` + validation.
6. `consumer/src/runner.rs` — the actual loop: `run_forever`, `run_one_iteration`, `RunError` (thiserror).
7. Tests — given/when/then, `should_*`, including config + runner inline + tests/runner_integration.rs.
8. Add a comment to `compose/docker-compose.yml` noting consumer is a binary that will be containerized later. **DO NOT** create a Dockerfile.
9. Session artifact at `.agent-sessions/01JSCA3W3RCNMSRKNPMQRTV4F0/`.

## Do NOT
- Implement S3 writes, DDB writes, embedding, or chunking.
- Create a Dockerfile.
- Touch `cli/`, `crates/recall-*/`, `ingestion-service/`, `query-service/`, `issue-poller/`, `schemas/`, `.github/`, `state/`.
- Push or open a PR.
