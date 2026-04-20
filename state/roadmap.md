# Recall — Phase 1 Roadmap

Derived from `PLAN.md` §6 Phase 1. Orchestrator owns further breakdown.
Phase 2 is a separate RLM loop with its own roadmap — do not add D*
tasks here.

Status markers: `[ ]` todo, `[>]` assigned, `[R]` in review, `[x]` done.
Each `[>]`/`[R]`/`[x]` line ends with `(owner: worker-N, branch: recall/…)`.
Dependencies, when present, use the prefix `[depends: M<x>-<y>]`.

## M0 — CLI + schema
- [x] M0-0 Cargo workspace + `CLAUDE.md` conventions (§8, §3.7) (owner: worker-1, branch: recall/bootstrap-cargo-workspace, merged 2026-04-19 @ 0d86543)
- [x] M0-1 Freeze `schemas/session.v1.json` + fixtures (§3.1) (owner: worker-2, branch: recall/schema-session-v1, merged 2026-04-19 @ a646277)
- [x] M0-2 JSON Schema validator + ULID helper crate (§3.1) (owner: worker-1, branch: recall/schema-validator-crate, merged 2026-04-19 @ e8e3d23)
- [x] M0-3 `recall init` subcommand (§3.7) (owner: worker-1, branch: recall/cli-init, merged 2026-04-19 @ 85bb1f7)
- [x] M0-4 `recall log` subcommand (§3.7) (owner: worker-1, branch: recall/cli-log, merged 2026-04-19 @ bf62c7a)
- [x] M0-5 `recall summarize --from-log` stub, no AI yet (§3.7) (owner: worker-1, branch: recall/cli-summarize, merged 2026-04-19 @ 1fdb833)
- [x] M0-6 `recall link-commits` subcommand (§3.7) (owner: worker-1, branch: recall/cli-link-commits, merged 2026-04-19 @ 2e6d3c0)
- [x] M0-7 Toolchain bump 1.82 → 1.88 + remove edition-2024 workarounds (owner: worker-1, branch: recall/toolchain-bump-185, merged 2026-04-19 @ b197fb4)
- [x] M0-8 Toolchain bump 1.88 → 1.94 (owner: worker-1, branch: recall/toolchain-bump-194, merged 2026-04-19 @ 0b2317d)

## M1 — Compose + Ingestion + Consumer
- [x] M1-1 `compose/docker-compose.yml` skeleton (MinIO, DynamoDB Local, opendata-vector) + CI workflow stub (§5) (owner: worker-3, branch: recall/compose-skeleton, merged 2026-04-19 @ 534bfe8)
- [x] M1-1a CI `compose-smoke` tolerance for unpublished `opendata-vector` image (follow-up from M1-1 review) (owner: worker-2, branch: recall/ci-vector-tolerance, merged 2026-04-19 @ ca033ab)
- [x] M1-2 Ingestion Service skeleton: axum, `/healthz`, shared-secret auth middleware (§3.4) (owner: worker-3, branch: recall/ingestion-service-skeleton, merged 2026-04-19 @ e50a7ec)
- [x] M1-3 Ingestion Service `POST /v1/sessions` → `RecallIngestor` trait + MockIngestor wiring (§3.4) **partial** (owner: worker-1, branch: recall/ingestion-sessions-wiring, merged 2026-04-19 @ d0c6aac) — real Ingestor wire-up deferred to M1-3b pending toolchain decision.
- [x] M1-3b Wire real `opendata_ingest::Ingestor` behind `RecallIngestor` trait (owner: worker-1, branch: recall/ingestion-opendata-ingestor-2, merged 2026-04-20 @ 1dc39d2)
- [x] M1-4 Consumer skeleton: `Collector::next_batch` loop + BatchSource trait seam (§3.5) (owner: worker-3, branch: recall/consumer-skeleton, merged 2026-04-19 @ dcb5ce8)
- [x] M1-5 Consumer: raw → MinIO `recall-raw`, minimal `recall_sessions` DDB row (§3.5) (owner: worker-3, branch: recall/consumer-s3-ddb, merged 2026-04-20 @ e33c6f8)
- [x] M1-6 `recall push` subcommand (§3.7) (owner: worker-1, branch: recall/cli-push, merged 2026-04-20 @ 4281f39)
- [x] M1-7 Compose integration test: `recall push` round-trip to DDB row (§5.3) (owner: worker-3, branch: recall/compose-integration-test, merged 2026-04-20 @ 69391d9)

## M2 — Embeddings + vector + commit GSI
- [x] M2-1 `Embedder` trait + `MockEmbedder` (deterministic hash-based) (§3.5) (owner: worker-2, branch: recall/embedder-mock, merged 2026-04-19 @ 539d585, Orchestrator rebased onto recall_common::Chunk)
- [x] M2-2 Token-aware chunker + recall-common shared types (§3.5) (owner: worker-3, branch: recall/chunker, merged 2026-04-19 @ 9afb72d)
- [x] M2-3 Consumer wires embedder + opendata-vector upsert (§3.5) (owner: worker-3, branch: recall/consumer-embed-vector, merged 2026-04-20 @ a8836b1)
- [x] M2-4 `commit_to_sessions` GSI + per-commit DDB fan-out (§3.5) (owner: worker-2, branch: recall/consumer-commit-gsi, merged 2026-04-20 @ aab9623)
- [x] M2-5 Exactly-once: `last_ingest_sequence` on `recall_sessions` + restart path (§3.5) (owner: worker-2, branch: recall/consumer-exactly-once, merged 2026-04-20 @ 7935e4f)

## M3 — Query Service + `recall query`
- [x] M3-1 Query Service skeleton: axum, `POST /v1/context` request/response types (§3.6) (owner: worker-2, branch: recall/query-service-skeleton, merged 2026-04-19 @ 500104d)
- [x] M3-2 Semantic branch: embed prompt + vector search with attribute filters (§3.6) (owner: worker-1, branch: recall/query-semantic-branch, merged 2026-04-20 @ 633c78f)
- [x] M3-3 Commit branch: `commit_to_sessions` GSI lookup + coverage scoring (§3.6) (owner: worker-1, branch: recall/query-commit-branch, merged 2026-04-20 @ f72d2be)
- [x] M3-4 Merge/rerank + truncate to `k` + S3 excerpt decoration (§3.6) (owner: worker-1, branch: recall/query-merge-rerank, merged 2026-04-20 @ 7039ccf)
- [x] M3-5 Secondary endpoints: `GET /v1/sessions/{id}`, `GET /v1/issues/{repo}/{number}` (§3.6) (owner: worker-2, branch: recall/query-secondary-endpoints, merged 2026-04-20 @ 49c80fc)
- [x] M3-6 `recall query` CLI (§3.7) (owner: worker-1, branch: recall/cli-query, merged 2026-04-20 @ 5d5f508)

## M4 — GitHub issue poller
- [x] M4-1 Poller binary: `gh api /repos/{owner}/{repo}/issues` with `since` watermark (§3.3) (owner: worker-3, branch: recall/issue-poller, merged 2026-04-19 @ 907da1f)
- [x] M4-1a `GithubClient` `Debug` impl redacts `token` (owner: worker-2, branch: recall/github-client-debug-redact, merged 2026-04-19 @ 01bc1a1)
- [x] M4-2a `POST /v1/issues` endpoint skeleton in Ingestion Service (stub + request types, 501 until M1-3 lands the `Ingestor::ingest` wiring) (§3.4) (owner: worker-3, branch: recall/ingestion-issues-stub, merged 2026-04-19 @ 4266c50)
- [x] M4-2b `POST /v1/issues` full wiring → `Ingestor::ingest` (§3.4) (owner: worker-2, branch: recall/ingestion-issues-real, merged 2026-04-20 @ 9ff5295)
- [x] M4-3 Wire poller → Ingestion Service with `(repo, issue_number, updated_at)` dedupe (§3.3) (owner: worker-3, branch: recall/poller-ingestion-sink, merged 2026-04-20 @ 38249f0)

## M5 — Dogfood
- [x] M5-1 `CLAUDE.md` additions: session artifact workflow (init/log/summarize/link-commits) (§3.7) (owner: worker-1, branch: recall/claude-md-session-workflow, merged 2026-04-19 @ 82e82a6)
- [x] M5-1a `recall init --session <ulid>` flag (owner: worker-2, branch: recall/cli-init-session-flag, merged 2026-04-19 @ 66f1ad6)
- [x] M5-1b `recall link-commits --all-on-branch` + CLAUDE.md touch-up (owner: worker-1, branch: recall/cli-link-commits-all-on-branch, merged 2026-04-19 @ eded923)
- [x] M5-2 `CLAUDE.md` additions: `recall query` in session kickoff (§3.7) (owner: worker-1, branch: recall/claude-md-query-kickoff, merged 2026-04-20 @ f483efc)
- [x] M5-3 End-to-end dogfood smoke test: compose up → init/log/push/query round-trip (§5, §6) (owner: worker-2, branch: recall/compose-smoke-e2e, merged 2026-04-20 @ 2af30f5)
- [x] M5-3a Consumer stamps `repo` attribute on vector upserts (owner: worker-2, branch: recall/consumer-vector-repo-attr, merged 2026-04-20 @ a64b782)
- [x] H0 Phase 2 handoff — draft `EXECUTION-PHASE-2.md` (owner: worker-1, branch: recall/phase-2-handoff, merged 2026-04-20 @ c88cb3e)

## Phase 1 exit gate
- [x] All M0–M5 above show `[x]`; `review-queue.md` and `blocked.md` are empty.
- [x] CI green on `main`: `cargo test --workspace` (394 tests), `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check`. Compose integration tests land in CI via the `compose-smoke` job (M1-7 + M5-3); `vector_preflight` step short-circuits gracefully while upstream `opendata-vector` image remains unpublished.
- [x] Orchestrator opened Phase 2 handoff per EXECUTION.md §7: `EXECUTION-PHASE-2.md` committed @ c88cb3e with D0–D4 roadmap + deploy/rollback roles. A human must start a new `/loop` runner against `EXECUTION-PHASE-2.md` to begin the Phase 2 loop; **this Phase 1 loop is done**.
