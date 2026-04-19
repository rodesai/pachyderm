# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/ingestion-opendata-ingestor-2` @ `74a76c9` (M1-3b OpendataIngestor real wiring, owner: worker-1). Re-take after M0-8 toolchain unblock. 177 workspace tests pass (+1 new: `should_construct_opendata_ingestor_from_env`, which runs without network thanks to `AmazonS3Builder::from_env()`'s lazy credential validation). Upstream API confirmed: `ingest::Ingestor::new(IngestorConfig, Arc<dyn common::clock::Clock>)` + `ingest::Ingestor::ingest(Vec<Bytes>, Bytes) -> Result<WriteHandle>`; MinIO endpoint + creds flow transparently through `AmazonS3Builder::from_env()` inside upstream. Added `opendata-common` + `prost` to `[workspace.dependencies]`. Keeps `MockIngestor` in `src/ingestor.rs` so the 7 existing integration tests drive unchanged. `/v1/issues` remains the 501 stub (M4-2b).
- branch `recall/consumer-s3-ddb` @ `f2a8f8e` (M1-5 Consumer S3 + DDB wiring, owner: worker-3). 194 workspace tests pass (+18 new: 5 brief-required scenarios + writer key-builder + MockWriter behavior + prost metadata round-trips + malformed-entry decode path). `CollectorSource` real `BatchSource` impl over `opendata_ingest::Collector` behind M1-4's trait seam. `Writer` with `aws-sdk-s3` + `aws-sdk-dynamodb` clients (targeting MinIO + DDB-Local via endpoint-URL config). 
  **Scope-fence clarification worth a CLAUDE.md touch:** CLAUDE.md's current "Phase 1 scope fence" line literally says "Do NOT add AWS SDK / `aws-sdk-*` dependencies". Worker-3's deps are AWS **SDK clients pointed at local MinIO/DDB** (per PLAN.md §5.1 which prescribes both); the fence intent was "no AWS cloud wiring" not "no SDK libraries." Reviewer should confirm this reading and suggest a CLAUDE.md tweak if needed.
  **Merge-time note (Orchestrator carries):** M1-5 added `aws-sdk-s3` / `aws-sdk-dynamodb` / `aws-config` / `prost` / `opendata-common` to root `[workspace.dependencies]`. M1-3b also added `opendata-common` + `prost`. Mechanical union at merge time; Cargo.lock churns substantially from the AWS SDK transitive tree (~3min build on first fresh compile worker-3 measured).

## Approved (ready to merge)

(none)

## Needs changes

(none)
