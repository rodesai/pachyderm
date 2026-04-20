# Log

## 2026-04-19T23:10:37Z

M1-3b re-take: toolchain is now 1.94 (M0-8), opendata-ingest @ de7dbd9 compiles cleanly. Upstream API confirmed: Ingestor::new(IngestorConfig, Arc<dyn common::Clock>) -> Result<Self>; Ingestor::ingest(Vec<Bytes>, Bytes) -> Result<WriteHandle>. ObjectStoreConfig::Aws { region, bucket } wired; AmazonS3Builder::from_env() called inside common::storage::factory::create_object_store so AWS_* env vars flow through without explicit plumbing on our side.

## 2026-04-19T23:10:46Z

Wrote ingestion-service/src/opendata_ingestor.rs: OpendataIngestor { inner: Ingestor, repo_default }. SessionIngestMetadata prost message with stable tags 1..5 (type/repo/source_id/document_id/ingestion_time_ms). ingest_session encodes proto then calls inner.ingest(vec![tarball], Bytes::from(encoded)) and returns metadata.document_id. Upstream errors wrapped as IngestError::Backend(format!("{err}")) — no type leak. Added opendata-common + prost to workspace [workspace.dependencies]; wired both + opendata-ingest into ingestion-service/Cargo.toml.

## 2026-04-19T23:10:53Z

lib.rs router() now reads RECALL_S3_BUCKET_INGEST and wires OpendataIngestor::new(&bucket, repo_default.clone()) via Arc<dyn RecallIngestor>. router_with_state unchanged — 7 pre-existing integration tests + 2 mock unit tests stay green. main.rs dropped the M1-3b-pending warn; now emits tracing::info!(bucket = %bucket, "ingestion-service started with OpendataIngestor"). AWS_* never logged.

## 2026-04-19T23:11:02Z

Tests: added should_construct_opendata_ingestor_from_env as #[tokio::test] (upstream BatchWriter::new spawns a tokio task so construction needs a runtime; AmazonS3Builder::from_env() is lazy so stub creds suffice offline). workspace cargo test: 177 passed / 0 ignored (baseline 176 + 1 new, no ignores). fmt + clippy -D warnings clean. Smoke: cargo run -p ingestion-service fails fast without env; with RECALL_INGESTION_AUTH_SECRET + RECALL_INGESTION_REPO_DEFAULT + RECALL_S3_BUCKET_INGEST + AWS_* it binds 0.0.0.0:<port> and logs 'ingestion-service started with OpendataIngestor bucket=recall-ingest'.
