//! Recall Consumer library.
//!
//! The consumer is a long-running binary that pulls batches off the
//! stateless-ingest manifest that `ingestion-service` populates and
//! (eventually) writes raw payloads to S3, embeds, upserts vectors, and
//! writes a `DynamoDB` system-of-record row. See `PLAN.md` §3.5 for the full
//! loop shape.
//!
//! **This milestone (M1-4) is the skeleton only** — the loop fetches
//! batches via a [`runner::BatchSource`] and logs them. S3 / DDB / embed
//! arrive in later milestones (M1-5, M2-3, M2-4).

pub mod config;
pub mod runner;

pub use config::ConsumerConfig;
pub use runner::{run_forever, run_one_iteration, RunError};
