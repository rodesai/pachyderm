# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/cli-push` @ `b178ec1` (M1-6 `recall push`, owner: worker-1). 209 workspace tests pass (+14). New cli subcommand tars+gzips a session dir, POSTs to ingestion-service's /v1/sessions with Authorization + X-Recall-Session-Id headers. Uses wiremock for 8 integration tests (zero real HTTP). Dep promotions: `tar`, `flate2`, `wiremock` to `[workspace.dependencies]`.
- branch `recall/ingestion-issues-real` @ `06c6f12` (M4-2b /v1/issues real wiring, owner: worker-2). 200 workspace tests pass (+5). Extends `RecallIngestor` trait with `ingest_issue(Bytes, IssueMetadata) -> Result<String>`; `OpendataIngestor` + `MockIngestor` both implement it. Parallel prost `IssueIngestMetadata` (not shared with Session — worker explicitly chose separate message types to avoid discriminant-confusion). Added `Serialize` to `IssueIngestRequest`/`IssueState` in types.rs so the handler re-serializes to canonical JSON. `issues_stub` deleted; real handler in `issues.rs`.
- branch `recall/consumer-embed-vector` @ `ba7247c` (M2-3 consumer embedder+vector upsert, owner: worker-3). 215 workspace tests pass (+20). Rolled a thin reqwest-based `HttpVectorClient` behind a local `VectorClient` trait because upstream `opendata-vector`'s Rust lib pulls SlateDB + full storage stack (too heavy for Consumer). Per-commit fan-out: vectors have `id = "{doc_id}:{chunk_index}:{commit_sha}"` or `"{doc_id}:{chunk_index}"` when commit_shas is empty (PLAN §3.8 option b). Pipeline extended to S3 → embed → vector → DDB; any failure aborts ack. MockEmbedder + MockVectorClient for tests. Added `recall-chunk` + `recall-embed` + `recall-common` + reqwest to consumer deps.

**Cross-branch merge note for Orchestrator:** M1-6 and M2-3 both touch root `Cargo.toml` (M1-6 promotes tar/flate2/wiremock; M2-3 doesn't, but its consumer/Cargo.toml changes are substantial). M4-2b touches only ingestion-service. Safe merge order: M1-6 → M4-2b → M2-3. Cargo.lock churn is small (reqwest + tar are already in the workspace).

## Approved (ready to merge)

(none)

## Needs changes

(none)
