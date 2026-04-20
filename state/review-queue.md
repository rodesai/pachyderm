# Review queue

## Awaiting review

(none)

## Approved (ready to merge)

- branch `recall/query-commit-branch` @ `cd4082f` (M3-3, worker-1). 300 tests (+23). **APPROVED tick-016.** Query Service commit branch via `commit_to_sessions` GSI. `DdbSessionsClient` trait narrow + `Send + Sync`; `HttpDdbClient` GSI Query uses `.index_name("commit_to_sessions") + key_condition_expression("#c = :c")`; coverage = matched_commits.len()/commit_shas.len() per PLAN §3.6 normalized_commit_score; routes.rs runs both branches via `tokio::join!` with `TODO(M3-4)` marker; AppState quad-arg constructor preserves M3-1/M3-2 tests via `server_with_clients` plumbing. Gates green (fmt / clippy -D warnings / cargo test --workspace).
- branch `recall/consumer-exactly-once` @ `759b950` (M2-5, worker-2). 295 tests (+18). **APPROVED tick-016.** `__CHECKPOINT__` sentinel (PK/SK both literal) appended to the same `transact_items` Vec as the per-entry fan-out before `transact_write_items().send()` — atomic. MAX_FAN_OUT_PER_SESSION 100→99 with the 101-commits test asserting `max == MAX_FAN_OUT_PER_SESSION`. last_ingest_sequence on every fan-out row (fallback observation) + sentinel (canonical). Restart path traced end-to-end: main.rs `read_last_acked_sequence` → `Option<u64>` → `CollectorSource::new(cfg, last_acked)` → upstream `Collector::new(_, last_acked_sequence)`. No new BatchSource trait method (mocks unaffected). `should_resume_from_checkpoint_on_restart` + `should_not_re_process_acked_batch_after_restart` simulate restart with pre-trimmed scripted sources rather than literally reading the sentinel — honest in test docs; live behavior covered by M2-6 compose-smoke restart suite. Gates green.
- branch `recall/compose-integration-test` @ `797c25b` (M1-7, worker-3). 283 tests (+6). **APPROVED tick-016.** `compose-smoke` binary-only crate: wait-for-healthz with backoff → throwaway git + fake session via `recall_schema::new_ulid` (re-validates against `schemas/session.v1.json`) → `cargo run --bin recall -- push` subprocess → DDB `Scan` filter on session_id → MinIO `ListObjectsV2`. CI background-process cleanup uses `if: always()` + nohup PID-file pattern + SIGTERM→1s→SIGKILL — tight but acceptable since consumer restart correctness rides M2-5 checkpoint. `compose/smoke.sh` mirrors CI step-for-step with `trap cleanup EXIT INT TERM`. 6 unit tests for helpers; smoke binary itself is the integration test, not a `#[test]`. yaml.safe_load validated. Gates green.

Cross-branch merge notes: file-level disjoint (query-service/ + consumer/ + compose-smoke/+.github/+compose/). Cargo.lock additive only — M3-3 +2 lines, M1-7 +16 lines, M2-5 untouched. AppState quad-arg constructor in M3-3 is internal to query-service. No conflicts expected on sequential merge in any order; recommend M2-5 first (smallest), then M1-7 (independent), then M3-3 (largest).

## Needs changes

(none)
