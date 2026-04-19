# Summary — M1-4 Consumer skeleton

Stood up `consumer/` as a new bin+lib crate `recall-consumer` that drives the stateless-ingest batch loop described in `PLAN.md` §3.5 — skeleton only (no S3 / DDB / embedding per M1-4 scope). Loop is factored so M1-5 can drop in the raw-to-MinIO write behind the same `BatchSource` interface.

## What landed

- `consumer/Cargo.toml` — bin+lib crate, workspace lints, minimal deps (anyhow, thiserror, serde, serde_json, tokio, tokio-util, tracing, tracing-subscriber, bytes, async-trait). `opendata-ingest` intentionally **not** wired this milestone — see "Upstream blocker".
- Root `Cargo.toml` — `consumer` added to `[workspace.members]`; `tokio-util = { version = "0.7", features = ["rt"] }` promoted to `[workspace.dependencies]`.
- `consumer/src/config.rs` — `ConsumerConfig { s3_endpoint, s3_bucket_ingest, poll_interval_ms }` with `from_env()` producing targeted anyhow errors per missing/invalid var and a positive-ints + non-empty-strings validator.
- `consumer/src/runner.rs` — `BatchSource` trait (async `next_batch` + `ack`), `run_forever_with_source` loop, `run_one_iteration` single-step helper (tests drive this to assert ordering without a wall-clock race), `RunError { Collector, Shutdown }` via thiserror, stub `process_batch` that structured-logs sequence + location + entries.
- `consumer/src/main.rs` — tracing init from `RUST_LOG` (default `info`), config load, SIGINT + SIGTERM handlers wired to a shared `CancellationToken` (unix-only `signal(SignalKind::terminate())`), exit 0 on graceful / non-zero on fatal.
- `compose/docker-compose.yml` — comment block noting `recall-consumer` has no Dockerfile yet and containerization is deferred to ~M1-7. No service block added per brief.

## Tests

15 new tests (11 inline + 4 integration), all `should_*` with given/when/then structure.

- `config.rs`: `should_reject_zero_poll_interval`, `should_reject_empty_bucket_name`, `should_construct_config_from_env`, `should_default_poll_interval_when_unset`, `should_error_when_endpoint_missing`.
- `runner.rs` (inline): `should_process_and_ack_batches_in_sequence`, `should_break_gracefully_on_cancel`, `should_return_collector_error_and_not_ack_when_processing_fails`, `should_sleep_between_batches_when_next_batch_returns_none`, `should_wake_sleep_immediately_on_cancel`, `should_run_forever_until_cancel_processes_available_batches`.
- `tests/runner_integration.rs`: the four brief-required scenarios against an in-memory scripted `BatchSource` — validates the full `run_forever_with_source` loop (including spawn-and-cancel) without hitting MinIO.

`cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` all green. Workspace total: **176 tests** (was 161 baseline → 15 new).

Smoke: `cargo run -p recall-consumer` without env vars fails with `RECALL_S3_ENDPOINT must be set (e.g. \`http://minio:9000\` in compose)` via the anyhow context chain and exits non-zero. With made-up env, the binary exits non-zero reporting the M1-5 pending-wire-up stub message.

## Upstream blocker (flagged for Reviewer/Orchestrator)

`opendata-ingest` at the pinned git-dep commit `de7dbd9` uses `Duration::from_mins(n)` in `ingest/src/config.rs`. That method sits behind the unstable `duration_constructors` feature (stabilized upstream at Rust 1.91). `rust-toolchain.toml` pins `1.88.0`, so `cargo check -p opendata-ingest` fails with `E0658`. The task brief stated "Toolchain is now 1.88 — `opendata-ingest::Collector` compiles" — in practice the crate had never been compiled by the workspace (no prior consumer) and does not compile on 1.88 at this SHA.

**Mitigation (no state/ touch per brief scope fence):** kept `opendata-ingest` out of `recall-consumer`'s `[dependencies]` and defined a local `Batch` struct that mirrors `CollectedBatch` 1:1, behind a narrow `BatchSource` trait. The M1-5 follow-up can (a) bump toolchain to ≥1.91, (b) land an upstream fix replacing `from_mins`, or (c) re-pin the git dep to a pre-regression commit — then add a single `CollectorSource` adapter file and swap it into `run_forever`. The trait seam is designed for exactly this one-file follow-up. Both `consumer/Cargo.toml` and `consumer/src/runner.rs` document the situation so the next worker hits it head-on.

## Scope compliance

Did **not** touch any of the restricted paths: `cli/`, `crates/recall-*/`, `ingestion-service/`, `query-service/`, `issue-poller/`, `schemas/`, `.github/`, `state/`. No Dockerfile created. No S3 / DDB / embed. No push / PR.
