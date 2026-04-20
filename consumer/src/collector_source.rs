//! `BatchSource` impl that wraps `opendata_ingest::Collector`.
//!
//! M2-5 scope: [`CollectorSource::new`] takes an
//! `Option<u64>` restart offset, which the binary entrypoint reads from
//! the `__CHECKPOINT__` sentinel DDB row via
//! [`crate::sequence::read_last_acked_sequence`]. `None` is first-run;
//! `Some(seq)` skips already-acked batches.
//!
//! Threading the offset through the constructor (rather than through a
//! second `initialize`-style trait method) keeps the
//! [`BatchSource`](crate::runner::BatchSource) trait minimal — mocks
//! don't have a Collector to rewind and just carry their own scripted
//! state. The real production path is the only site that needs the
//! offset, and it already constructs through this entry point.
//!
//! The upstream `Collector` takes `&mut self` on both `next_batch` and
//! `ack`; the [`BatchSource`] trait takes `&self`. We wrap the collector
//! in a `tokio::sync::Mutex` so concurrent callers serialize, matching
//! the upstream's single-consumer contract.

use std::sync::Arc;

use async_trait::async_trait;
// The upstream crates rename at the lib level: `opendata-ingest` → `ingest`,
// `opendata-common` → `common`. We import via the lib names; the workspace
// `[dependencies]` entries are the package (wire) names.
use common::storage::config::{AwsObjectStoreConfig, ObjectStoreConfig};
use ingest::{CollectedBatch, Collector, CollectorConfig};
use tokio::sync::Mutex;

use crate::runner::{Batch, BatchSource};

/// Configuration for [`CollectorSource::new`].
///
/// Fields map 1:1 onto what upstream's `CollectorConfig` needs; the wrapper
/// exists so the `main` binary can read its vars without pulling
/// `opendata-common` into `consumer/src/main.rs`.
#[derive(Clone, Debug)]
pub struct CollectorSourceConfig {
    /// AWS region to advertise. For `MinIO` any string is accepted — default
    /// `us-east-1`.
    pub region: String,
    /// Ingest bucket (where `ingestion-service` writes the manifest and
    /// data batches). PLAN §5.1: `recall-ingest`.
    pub bucket: String,
    /// Path to the queue manifest inside the bucket. Defaults to upstream's
    /// `ingest/manifest` (see `opendata_ingest::CollectorConfig` default).
    pub manifest_path: String,
    /// Path prefix for data batch objects. Defaults to upstream's `ingest`.
    pub data_path_prefix: String,
    /// Collector GC interval — how often garbage collection runs over the
    /// manifest. Upstream default is 5 minutes; we match.
    pub gc_interval: std::time::Duration,
    /// Minimum age before an unreferenced batch is GC-eligible. Upstream
    /// default is 10 minutes.
    pub gc_grace_period: std::time::Duration,
}

impl CollectorSourceConfig {
    /// Sensible defaults matching upstream's serde-default behavior.
    #[must_use]
    pub fn new(region: impl Into<String>, bucket: impl Into<String>) -> Self {
        Self {
            region: region.into(),
            bucket: bucket.into(),
            manifest_path: "ingest/manifest".to_string(),
            data_path_prefix: "ingest".to_string(),
            gc_interval: std::time::Duration::from_secs(5 * 60),
            gc_grace_period: std::time::Duration::from_secs(10 * 60),
        }
    }
}

/// Production `BatchSource` — drives `opendata_ingest::Collector` against
/// a MinIO-backed bucket.
pub struct CollectorSource {
    // `Collector::{next_batch, ack}` need `&mut self`; wrap in a tokio
    // Mutex so the trait's `&self` signature still holds. The async-aware
    // mutex is right here because the guarded operations are async and
    // can await I/O.
    inner: Arc<Mutex<Collector>>,
}

impl CollectorSource {
    /// Build a new [`CollectorSource`]. Translates the wrapper's config
    /// into upstream's `CollectorConfig` (using `ObjectStoreConfig::Aws`
    /// for `MinIO` — endpoint URL is injected via the `AWS_ENDPOINT_URL`
    /// env var, same way `MinIO` is configured for the AWS SDK; upstream
    /// reads via `AmazonS3Builder::from_env`).
    ///
    /// `last_acked_sequence` (M2-5): `None` on first run, `Some(seq)`
    /// when restarting against a populated DDB. The binary reads the
    /// value off the `__CHECKPOINT__` sentinel row (see
    /// [`crate::sequence::read_last_acked_sequence`]) and hands it
    /// through here. Passed verbatim to upstream's `Collector::new`
    /// which fast-forwards the manifest cursor.
    ///
    /// # Errors
    /// Surfaces the upstream `opendata_ingest::Error` wrapped in
    /// `anyhow::Error` so the trait's error type stays uniform across
    /// impls.
    pub async fn new(
        cfg: CollectorSourceConfig,
        last_acked_sequence: Option<u64>,
    ) -> anyhow::Result<Self> {
        let upstream = CollectorConfig {
            object_store: ObjectStoreConfig::Aws(AwsObjectStoreConfig {
                region: cfg.region,
                bucket: cfg.bucket,
            }),
            manifest_path: cfg.manifest_path,
            data_path_prefix: cfg.data_path_prefix,
            gc_interval: cfg.gc_interval,
            gc_grace_period: cfg.gc_grace_period,
        };
        let collector = Collector::new(upstream, last_acked_sequence)
            .await
            .map_err(|e| anyhow::anyhow!("Collector::new failed: {e}"))?;
        Ok(Self {
            inner: Arc::new(Mutex::new(collector)),
        })
    }
}

fn translate(batch: CollectedBatch) -> Batch {
    Batch {
        entries: batch.entries,
        sequence: batch.sequence,
        location: batch.location,
    }
}

#[async_trait]
impl BatchSource for CollectorSource {
    async fn next_batch(&self) -> Result<Option<Batch>, anyhow::Error> {
        let mut guard = self.inner.lock().await;
        let next = guard
            .next_batch()
            .await
            .map_err(|e| anyhow::anyhow!("Collector::next_batch failed: {e}"))?;
        Ok(next.map(translate))
    }

    async fn ack(&self, sequence: u64) -> Result<(), anyhow::Error> {
        let mut guard = self.inner.lock().await;
        guard
            .ack(sequence)
            .await
            .map_err(|e| anyhow::anyhow!("Collector::ack failed: {e}"))?;
        Ok(())
    }
}
