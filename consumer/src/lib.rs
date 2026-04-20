//! Recall Consumer library.
//!
//! The consumer is a long-running binary that pulls batches off the
//! stateless-ingest manifest that `ingestion-service` populates, writes
//! raw payloads to S3 (`MinIO` in compose), chunks + embeds each doc,
//! upserts vectors into opendata-vector, and writes a session row to
//! `DynamoDB`. See `PLAN.md` §3.5 for the full loop shape.
//!
//! **M2-5 scope**: exactly-once restart via the `__CHECKPOINT__` sentinel
//! DDB row (see [`sequence`]). Closes the leaky-orphan loop M1-5 left
//! open — `last_ingest_sequence` now advances atomically with each
//! entry's session fan-out via `TransactWriteItems`, and startup reads
//! it back to pass `Collector::new(Some(seq))` so the consumer never
//! re-processes a batch it already acked.

pub mod chunking;
pub mod collector_source;
pub mod config;
pub mod ddb_schema;
pub mod proto;
pub mod runner;
pub mod sequence;
pub mod vector_client;
pub mod writer;

pub use chunking::{default_bundle, ChunkerBundle};
pub use collector_source::{CollectorSource, CollectorSourceConfig};
pub use config::ConsumerConfig;
pub use ddb_schema::{ensure_tables, SchemaError, SessionsTableSchema, COMMIT_SHA_NONE};
pub use proto::{EntryPayload, IngestMetadata};
pub use runner::{run_forever, run_one_iteration, BatchSource, RunError};
pub use sequence::{
    build_checkpoint_item, build_checkpoint_put, read_last_acked_sequence, SequenceError,
    CHECKPOINT_SENTINEL, LAST_INGEST_SEQUENCE_ATTR,
};
pub use vector_client::{HttpVectorClient, MockVectorClient, Vector, VectorClient, VectorError};
pub use writer::{Entry, EntryWriter, MockPipeline, MockWriter, WriteError, Writer};
