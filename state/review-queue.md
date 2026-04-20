# Review queue

## Awaiting review

- branch `recall/query-commit-branch` @ `cd4082f` (M3-3, worker-1). 300 tests (+23). DdbSessionsClient trait + HttpDdbClient (aws-sdk-dynamodb query+batch_get_item); commit_branch.rs scoring by coverage (matched/requested); routes.rs runs semantic + commit branches via tokio::join!, concatenates + truncates (merge/rerank is M3-4, marked TODO). AppState gains `ddb_client`.
- branch `recall/consumer-exactly-once` @ `759b950` (M2-5, worker-2). 295 tests (+18). Chose `__CHECKPOINT__` sentinel row (PK/SK `__CHECKPOINT__/__CHECKPOINT__`) over MAX(Scan); written in the same TransactWriteItems as the session fan-out. MAX_FAN_OUT_PER_SESSION dropped 100→99 to reserve the sentinel slot. `last_ingest_sequence` lives on every fan-out row (canonical source = sentinel). `CollectorSource::new(cfg, Option<u64>)` pass-through to upstream's same-shape Collector::new; no new trait method.
- branch `recall/compose-integration-test` @ `797c25b` (M1-7, worker-3). 283 tests (+6 compose-smoke unit). New binary-only `compose-smoke/` crate runs healthz waits → fake session dir → `recall push` subprocess → DDB scan → MinIO ListObjectsV2 verification. CI job extended: nohup background processes for ingestion-service + consumer, PID capture, SIGTERM→SIGKILL teardown, failure log upload. `compose/smoke.sh` for local repro. yaml.safe_load validation pass.

Cross-branch merge notes: M3-3 touches query-service/; M2-5 touches consumer/; M1-7 touches compose-smoke/ (new), .github/workflows/ci.yml, compose/smoke.sh. Disjoint. M2-5 changes MAX_FAN_OUT_PER_SESSION from 100 to 99 — trivial Cargo.toml-less change. M1-7 adds compose-smoke to workspace members; M3-3 adds aws-sdk-dynamodb to query-service deps (already workspace).

## Approved (ready to merge)

(none)

## Needs changes

(none)
