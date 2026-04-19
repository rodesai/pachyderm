# Log

## 2026-04-19T22:27:16Z

Scaffolded consumer/ crate as bin+lib (recall-consumer). Added consumer to [workspace.members]. Added tokio-util = { version = "0.7", features = ["rt"] } to [workspace.dependencies].

## 2026-04-19T22:27:23Z

Inspected upstream opendata-ingest Collector API at ~/.cargo/git/checkouts/opendata-8d19f521b5589529/de7dbd9/ingest/src/collector.rs. Signature: Collector::new(config, last_acked_sequence) -> Result<Self>; pub async fn next_batch(&mut self) -> Result<Option<CollectedBatch>>; pub async fn ack(&mut self, sequence: u64) -> Result<()>. CollectedBatch { entries: Vec<Bytes>, sequence: u64, location: String, metadata: Vec<Metadata> }. Matches PLAN.md §3.5 shape.

## 2026-04-19T22:27:33Z

UPSTREAM TOOLCHAIN INCOMPAT: opendata-ingest/src/config.rs uses Duration::from_mins (unstable library feature duration_constructors, stabilized in Rust 1.91), but rust-toolchain.toml pins 1.88.0. cargo check -p opendata-ingest fails with E0658. Mitigation: kept opendata-ingest out of consumer/Cargo.toml dependencies for M1-4; defined local Batch type that mirrors CollectedBatch 1:1 behind a BatchSource trait seam. Production CollectorSource wrapper deferred to M1-5 alongside the raw-to-MinIO write. Documented in consumer/Cargo.toml + runner.rs module doc. Flagged for Reviewer/Orchestrator in worker report.

## 2026-04-19T22:27:39Z

Implemented config.rs (ConsumerConfig::from_env, validate), runner.rs (BatchSource trait, run_forever, run_one_iteration, RunError), main.rs (tracing init, signal handlers, tokio-util CancellationToken). run_forever errors out for now (wire-up is M1-5) but run_forever_with_source drives the full loop against any BatchSource.

## 2026-04-19T22:27:47Z

Tests: 5 inline config tests (should_reject_zero_poll_interval, should_reject_empty_bucket_name, should_construct_config_from_env, should_default_poll_interval_when_unset, should_error_when_endpoint_missing). 6 inline runner tests (process_and_ack_batches_in_sequence, break_gracefully_on_cancel, return_collector_error_and_not_ack_when_processing_fails, sleep_between_batches_when_next_batch_returns_none, wake_sleep_immediately_on_cancel, run_forever_until_cancel_processes_available_batches). 4 integration tests in consumer/tests/runner_integration.rs. All pass.

## 2026-04-19T22:27:53Z

cargo fmt + cargo clippy --workspace --all-targets -- -D warnings clean. cargo test --workspace: 176 passed (was 161 baseline), delta of 15 new tests. Smoke: cargo run -p recall-consumer without env vars fails with 'RECALL_S3_ENDPOINT must be set' via anyhow context chain, exit non-zero. With made-up env the binary exits non-zero reporting the M1-5 stub message.

## 2026-04-19T22:28:00Z

compose/docker-compose.yml: added a comment block noting the recall-consumer service is intentionally not wired (no Dockerfile yet; containerization deferred to ~M1-7 per brief). Did not touch any restricted paths (cli/, crates/recall-*/, ingestion-service/, query-service/, issue-poller/, schemas/, .github/, state/).
