# Log — Reviewer tick 013

## 2026-04-20T00:05Z — setup

- Read EXECUTION.md §5, state/decisions.md (5 entries), state/blocked.md (empty of open), state/review-queue.md (two awaiting entries: M1-3b @ 74a76c9, M1-5 @ f2a8f8e).
- Confirmed main tip `fb5fb9b` (Orchestrator queue entry).
- Existing worktree for M1-5 at `/home/ubuntu/pachyderm-m15`. Added `/tmp/review-m1-3b` for the other.

## 2026-04-20T00:10Z — M1-3b inspection

- Diff: +184 in `opendata_ingestor.rs`, +9/-0 in `main.rs`, +2 workspace deps (`opendata-common`, `prost`), +14 in `ingestion-service/Cargo.toml`. Lock churn is the expected transitive bloom from `opendata-ingest`/`slatedb`/`prost-derive`.
- `router()` calls `.expect("OpendataIngestor init failed")`. Message is actionable — it names the struct and the operation that failed. Acceptable given `main.rs` has already validated env vars upstream.
- `MockIngestor` is at `pub struct MockIngestor` in `src/ingestor.rs` (NOT `#[cfg(test)]`). Cross-crate tests import it — fine, trait-seam pattern per CLAUDE.md.
- `SessionIngestMetadata` prost tags 1..5 stable. Matches consumer's `IngestMetadata` 1..5 exactly (both encode `type_`/`repo`/`source_id`/`document_id`/`ingestion_time_ms`).
- No secrets logged in `main.rs`. Tracing-info line logs `bucket` only; creds flow through `AmazonS3Builder::from_env()` inside upstream.

## 2026-04-20T00:20Z — M1-3b gate runs

- `cargo fmt --all -- --check`: clean ✓
- `cargo clippy --workspace --all-targets -- -D warnings`: clean ✓
- `cargo test --workspace`: 177 passed, 0 failed ✓
- Targeted run `cargo test -p ingestion-service --lib opendata_ingestor::tests::should_construct_opendata_ingestor_from_env`: **exit 0 without network**. `AmazonS3Builder::from_env()` is lazy as worker claims. The test's `unsafe { set_var }` block is flagged in a comment with rationale — acceptable.

## 2026-04-20T00:30Z — M1-5 inspection

- Diff: +4336/-277 across 16 files. Heavy in Cargo.lock (AWS SDK transitive bloom). Core additions: `collector_source.rs` (137), `proto.rs` (246), `writer.rs` (495), runner.rs (+543).
- `CollectorSource::next_batch` wraps upstream `Collector::next_batch` under a `tokio::sync::Mutex` (needed because upstream takes `&mut self`; trait takes `&self`). Handles `None` (empty queue) gracefully — propagates as `Ok(None)` → runner sleeps.
- `Writer::process_entry`: step 1 S3 `put_object`, step 2 DDB `put_item`, returns `Ok(())` only if both succeeded. Ordering enforced.
- Tests:
  - `should_write_raw_to_s3_before_ddb_row` (pass): uses `MockWriter::fail_ddb` so the recorded `MockCall { did_s3: true, did_ddb: false }` proves S3-first.
  - `should_not_ack_when_s3_write_fails` (pass): confirms `source.acks().is_empty()`; writer errs before DDB attempt.
  - `should_not_ack_when_ddb_write_fails` (pass): confirms `did_s3 = true`, `did_ddb = false`, `acks.is_empty()`. The leaky-orphan behavior is implicitly documented via the test's presence and the `writer.rs` module header comment ("M1-5 scope: linear S3 → DDB → return. No exactly-once (M2-5 lands the `last_ingest_sequence` + restart path)") — acceptable.
- `MockWriter` / `MockCall` are `pub` in `writer.rs` (re-exported via `lib.rs`), not `#[cfg(test)]`. Same rationale as `MockIngestor` — cross-crate tests in `consumer/tests/runner_integration.rs` consume them. Call out in review-queue entry as scope note, not blocker.
- No secrets logged. `main.rs` logs `endpoint` (non-secret URL) + bucket name + poll_ms. `writer.rs::from_env` only checks existence of `AWS_ACCESS_KEY_ID`/`SECRET_ACCESS_KEY` — does not print their values even on error.
- AWS SDK versions (resolved): `aws-sdk-s3 1.124.0`, `aws-sdk-dynamodb 1.107.0`, `aws-config 1.8.14`. Current stable lines. `prost 0.13.5` matches M1-3b's workspace dep.

## 2026-04-20T00:45Z — M1-5 gate runs

- `cargo fmt --all -- --check`: clean ✓
- `cargo clippy --workspace --all-targets -- -D warnings`: clean ✓
- `cargo test --workspace`: 194 passed, 0 failed ✓

## 2026-04-20T00:50Z — scope-fence analysis

- CLAUDE.md §"Phase 1 scope fence" line: `Do NOT add … AWS SDK / aws-sdk-* dependencies`. This is a straight-up false-positive against M1-5, which PLAN.md §3.5 explicitly prescribes (`s3.put_object`, `ddb.put_item`) against MinIO/DDB-Local.
- PLAN.md §6 line 388 shares the same blanket language — if we fix CLAUDE.md we should mirror the fix into PLAN.md to keep them aligned.
- Recommendation: rewrite the bullet to distinguish **AWS cloud wiring** (banned in Phase 1) from **AWS SDK clients pointed at compose-local endpoints** (required by PLAN.md §3.5 and §5.1). Suggested new bullet: `AWS cloud wiring (real accounts, IAM, S3 buckets, DynamoDB tables, ECR, Fargate, RDS). AWS SDK client libraries pointed at compose-local MinIO / DDB-Local via endpoint-URL overrides are fine — that is how PLAN.md §3.5 is specified.`
- Durable rule warrants a `decisions.md` entry so future ticks don't retread.

## 2026-04-20T01:00Z — cross-branch merge preview

- Both branches add the same `opendata-common` + `prost` lines to `[workspace.dependencies]`, in alphabetical order, identical version strings. Mechanical union at merge time. No conflict.
- M1-5 additionally adds `aws-config` / `aws-sdk-s3` / `aws-sdk-dynamodb` alphabetically. None of those exist on M1-3b. Merge order: land M1-3b first (smaller, cleaner), then M1-5 rebases trivially; or land M1-5 first, M1-3b's opendata-common/prost lines become no-ops (already present).

## 2026-04-20T01:05Z — verdicts

- **M1-3b**: APPROVE. 177/177 green, from_env runs offline (confirmed), prost shape stable, no secret logs.
- **M1-5**: APPROVE-WITH-NOTE. 194/194 green, ordering + ack-withholding verified, AWS SDK deps are legitimate against PLAN.md §3.5. Note = the scope-fence rewrite recommendation for CLAUDE.md, which the Orchestrator should land as a small follow-up (one-line edits to CLAUDE.md + PLAN.md; not a rework of the M1-5 branch itself).

## 2026-04-20T06:35:38Z

tick-013 reviewer session artifact validated
