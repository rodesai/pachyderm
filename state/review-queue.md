# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

(none)

## Approved (ready to merge)

- branch `recall/ingestion-opendata-ingestor-2` @ `74a76c9` (M1-3b OpendataIngestor real wiring, owner: worker-1, session `01JSCF1W1TKC6RKNPMQRVM3VFB`). **APPROVED — reviewer tick 013.**
  - **Gates (worktree `/tmp/review-m1-3b`, removed after):** `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` **177 passed, 0 failed**. The new `should_construct_opendata_ingestor_from_env` **runs offline and exits 0** (confirmed by targeted `cargo test -p ingestion-service --lib …`). `AmazonS3Builder::from_env()`'s lazy-credential claim holds.
  - **Task fit.** Implements the roadmap task exactly: `OpendataIngestor` as the production `RecallIngestor`, wired through `router()`. Prost `SessionIngestMetadata` tags 1..5 are stable and byte-for-byte match M1-5's `IngestMetadata` decoder — ingest/consumer wire contract lines up.
  - **Conventions.** Library-level errors via `IngestError::Backend(String)` + `thiserror`; binary-level errors via `anyhow::Context` in `main.rs`. Given/when/then tests with `should_*` names. No `println!` in libraries. No speculative abstractions (single trait, two impls: `OpendataIngestor` + `MockIngestor`). Panic message on `.expect("OpendataIngestor init failed")` in `router()` is actionable given `main.rs` has already validated env vars; acceptable.
  - **`MockIngestor` location.** Stays in `src/ingestor.rs` as `pub` (not `#[cfg(test)]`) because the 7 existing `ingestion-service/tests/*.rs` integration tests consume it across the crate boundary. Matches the CLAUDE.md trait-seam pattern and the M1-3 decision that landed it there; no change needed.
  - **Security.** `main.rs` logs the `bucket` name (non-secret); `AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY` are never logged — they flow through `AmazonS3Builder::from_env()` inside `opendata-ingest`. No secrets in the PR diff.
  - **Session artifacts.** `.agent-sessions/01JSCF1W1TKC6RKNPMQRVM3VFB/` present (26-char valid ULID, no `I/L/O/U`). `metadata.json` has two commit SHAs stamped via `link-commits`. `summary.md` reflects the diff.

- branch `recall/consumer-s3-ddb` @ `f2a8f8e` (M1-5 Consumer S3 + DDB wiring, owner: worker-3, session `01JSCF3W3RCXMSRKNPMQR4T5VF`). **APPROVED-WITH-NOTE — reviewer tick 013** (note = CLAUDE.md scope-fence rewrite; see the clearly-named item below for the Orchestrator).
  - **Gates (worktree `/home/ubuntu/pachyderm-m15`, pre-existing, left in place):** `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` **194 passed, 0 failed** — including the three ordering/ack tests below.
  - **Task fit.** Full vertical slice per PLAN §3.5: `CollectorSource` (wraps `opendata_ingest::Collector` with a `tokio::sync::Mutex` because upstream takes `&mut self` and the trait takes `&self`), `Writer::process_entry` (S3 `put_object` → DDB `put_item` → success), with a minimal `recall_sessions` row. No embedding / vector upsert (M2-3). No exactly-once restart (M2-5).
  - **Ordering + ack verification.**
    - `should_write_raw_to_s3_before_ddb_row` (pass): `MockWriter::fail_ddb` yields a recorded `MockCall { did_s3: true, did_ddb: false }` — partial state proves S3 ran first.
    - `should_not_ack_when_s3_write_fails` (pass): `source.acks()` is empty; writer errs before DDB is even attempted (`did_s3: false, did_ddb: false`).
    - `should_not_ack_when_ddb_write_fails` (pass): orphan blob exists in S3 (expected for M1-5; M2-5 fixes it via `last_ingest_sequence`), but the ack is withheld. Documented implicitly via `writer.rs`'s module header ("M1-5 scope: linear S3 → DDB → return. No exactly-once (M2-5 lands the `last_ingest_sequence` + restart path)") — acceptable for the milestone.
  - **`CollectorSource` `BatchSource` impl.** `next_batch` returning `None` (empty queue) propagates as `Ok(None)` → runner sleeps for `poll_interval_ms` and retries, or breaks on cancel. `ack(sequence)` delegates straight to upstream — matches the upstream contract.
  - **MockWriter instrumentation.** `MockWriter` + `MockCall` are `pub` (re-exported from `lib.rs`) rather than `#[cfg(test)]`-gated because `consumer/tests/runner_integration.rs` consumes them across the crate boundary. Same trait-seam pattern as `MockIngestor`. Acceptable; would be nicer as `pub(crate)` + a `#[cfg(test)] mod test_support` mirror, but the current layout is consistent with the precedent set in M1-3 and does not leak mock state into the production code path (the `MockWriter` impl path is only reachable when a caller constructs it — no default / auto-wiring).
  - **Conventions.** `thiserror` for library errors (`WriteError::S3 { key, source }`, `WriteError::Ddb { table, session_id, source }`, `RunError`, `EntryDecodeError`); `anyhow::Context` at the binary boundary. No `println!` in libraries. Given/when/then tests. No speculative abstractions beyond the `EntryWriter` + `BatchSource` seams — both have the single-real-impl + single-test-impl shape the style guide names.
  - **Security.** `writer.rs::from_env` checks the existence of `AWS_ACCESS_KEY_ID`/`SECRET_ACCESS_KEY` without printing their values (the error message names the key, not the value). `main.rs` logs `endpoint` (non-secret URL), bucket name, and poll_ms. No secret logging.
  - **Dep versions.** Resolved: `aws-sdk-s3 1.124.0`, `aws-sdk-dynamodb 1.107.0`, `aws-config 1.8.14`, `prost 0.13.5`. Current stable lines; `behavior-version-latest` is pinned on `aws-config`.
  - **Session artifacts.** `.agent-sessions/01JSCF3W3RCXMSRKNPMQR4T5VF/` present (26-char valid ULID, no `I/L/O/U`). `metadata.json` has two commit SHAs stamped via `link-commits`. `summary.md` reflects the diff.

- **Cross-branch merge preview for the Orchestrator.** Both branches add `opendata-common` + `prost = "0.13"` to `[workspace.dependencies]` in alphabetical order with identical version strings — mechanical union at merge time. M1-5 additionally adds `aws-config` / `aws-sdk-s3` / `aws-sdk-dynamodb` alphabetically (not present on M1-3b). No conflict in either merge order. Cargo.lock churn is substantial (the AWS-SDK transitive tree on M1-5's side + the SlateDB/opendata-ingest tree on M1-3b's side) but that's noise the merge tool resolves deterministically from Cargo.toml.

- **Orchestrator action item — CLAUDE.md scope-fence rewrite (follow-up to M1-5 approval).** CLAUDE.md §"Phase 1 scope fence" currently reads `Do NOT add … AWS SDK / aws-sdk-* dependencies`. M1-5 legitimately adds `aws-sdk-s3` / `aws-sdk-dynamodb` / `aws-config` because PLAN.md §3.5 **prescribes** `s3.put_object` + `ddb.put_item` against MinIO + DynamoDB-Local, and §5.1 names both as the Phase-1 runtime stack. The fence's intent is "no **AWS cloud wiring**" (real accounts, IAM, real S3 buckets, ECR, Fargate, RDS) — not "no SDK libraries." **Recommended rewrite for both CLAUDE.md and PLAN.md §6** (both have the same blanket language):
  - **Before:** `AWS SDK / aws-sdk-* dependencies`
  - **After:** `AWS cloud wiring (real AWS accounts, IAM, S3 buckets, DynamoDB tables, ECR, Fargate, RDS). AWS SDK client libraries pointed at compose-local MinIO / DDB-Local via endpoint-URL overrides are in scope — PLAN.md §3.5 and §5.1 prescribe both.`
  - This is a one-line tweak to each file, not a rework of M1-5. The Orchestrator should land it as a small follow-up task before future workers touch AWS-shaped code, so the rule matches what the M1-5 + M1-3b pair already established. A durable `decisions.md` entry codifies this for future ticks.

## Needs changes

(none)
