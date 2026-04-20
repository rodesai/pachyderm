//! Recall Consumer library.
//!
//! The consumer is a long-running binary that pulls batches off the
//! stateless-ingest manifest that `ingestion-service` populates and
//! writes raw payloads to S3 (`MinIO` in compose) plus a session row to
//! `DynamoDB`. See `PLAN.md` §3.5 for the full loop shape.
//!
//! **M1-5 scope**: S3 + DDB vertical slice. Embedding + vector upsert
//! land in M2-3; exactly-once restart in M2-5.

pub mod collector_source;
pub mod config;
pub mod proto;
pub mod runner;
pub mod writer;

pub use collector_source::{CollectorSource, CollectorSourceConfig};
pub use config::ConsumerConfig;
pub use proto::{EntryPayload, IngestMetadata};
pub use runner::{run_forever, run_one_iteration, BatchSource, RunError};
pub use writer::{Entry, EntryWriter, MockWriter, WriteError, Writer};
