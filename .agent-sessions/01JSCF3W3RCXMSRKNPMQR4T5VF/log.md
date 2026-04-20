# Log

## 2026-04-19T23:26:12Z

Task M1-5: Consumer → MinIO + DDB row. Branch recall/consumer-s3-ddb from main 2ae1faa.

## 2026-04-19T23:26:18Z

Added opendata-common + prost + aws-sdk-s3 + aws-sdk-dynamodb + aws-config to [workspace.dependencies]. Consumer gets opendata-ingest + opendata-common + prost + aws-sdk-{s3,dynamodb} + aws-config + recall-schema in [dependencies].

## 2026-04-19T23:26:25Z

Created consumer/src/collector_source.rs (CollectorSource wraps opendata_ingest::Collector via tokio Mutex + ObjectStoreConfig::Aws{region,bucket}; passes None for last_acked_sequence — M2-5 will wire the DDB-stored value). Imports via lib names: common:: and ingest:: (upstream crates use [lib] name override).

## 2026-04-19T23:26:34Z

Created consumer/src/writer.rs: Entry {session_metadata: recall_schema::SessionMetadata, document_id, raw_bytes, source_type} with s3_key() = {type}/{repo}/{session_id}/{document_id}.json. EntryWriter trait + concrete Writer (aws-sdk-s3 with force_path_style for MinIO + aws-sdk-dynamodb, endpoint URLs via RECALL_S3_ENDPOINT/RECALL_DDB_ENDPOINT). MockWriter records did_s3/did_ddb per call so ordering is testable; fail_s3/fail_ddb configure injected errors. DDB row: session_id (PK) + repo + s3_prefix + commit_shas(L) + started_at + finished_at(opt) + tags(L).

## 2026-04-19T23:26:42Z

Created consumer/src/proto.rs: prost Message 'IngestMetadata' (tags 1-5) matching ingestion-service::ingestor::SessionMetadata; EntryPayload as JSON+base64 (hand-rolled codec to avoid a base64 dep) carrying session_metadata/document_id/raw — the per-entry wire form for M1-5. When M1-3b lands and finalizes the real proto contract, M2-3 can swap encode/decode.

## 2026-04-19T23:26:49Z

Rewrote consumer/src/runner.rs: run_forever(cfg, source, writer, cancel) takes Arc<dyn BatchSource> + Arc<dyn EntryWriter>; process_batch decodes each entry via EntryPayload::decode, builds Entry, calls writer.process_entry. Fail-loud on any entry error — ack skipped so retry re-reads. RunError variants: Collector / Decode {seq,idx,source} / Write {seq,idx,source} / Shutdown.

## 2026-04-19T23:26:58Z

Tests: 5 task-required scenarios (should_write_raw_to_s3_before_ddb_row / should_not_ack_when_s3_write_fails / should_not_ack_when_ddb_write_fails / should_ack_only_after_all_entries_in_batch_processed / should_handle_batch_with_multiple_entries_in_sequence) — implemented both as inline runner.rs tests AND in tests/runner_integration.rs. Plus: writer.rs unit tests (s3_key builder, mock fail_s3/fail_ddb record shapes), proto.rs (base64 round-trip, EntryPayload round-trip, IngestMetadata prost round-trip), runner.rs should_surface_decode_error_when_entry_is_malformed. Baseline 176 → 194 (+18 new). cargo fmt / clippy --workspace --all-targets -D warnings / test all green.

## 2026-04-19T23:27:07Z

Smoke: cargo run -p recall-consumer with stubbed env (RECALL_S3_ENDPOINT=http://127.0.0.1:9999 / RECALL_DDB_ENDPOINT=http://127.0.0.1:9998 / dummy AWS creds / AWS_ENDPOINT_URL=…9999 / AWS_ALLOW_HTTP=true) logs 'recall-consumer: starting' then fails at CollectorSource::new with clear diagnostic (S3 connection-refused after 10 retries, per object_store's retry policy). Missing creds or missing RECALL_S3_ENDPOINT short-circuit with targeted anyhow contexts.
