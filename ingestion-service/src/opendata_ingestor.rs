//! `OpendataIngestor` — production `RecallIngestor` impl that wraps
//! [`opendata_ingest::Ingestor`].
//!
//! Wire path: the axum handler in `sessions::ingest_session` builds a
//! typed [`SessionMetadata`], and this impl:
//!
//! 1. Encodes the metadata into a prost `SessionIngestMetadata` protobuf
//!    (stable tags 1..5), matching the opaque `metadata: Bytes` shape that
//!    upstream expects.
//! 2. Calls `Ingestor::ingest(vec![tarball], metadata_bytes)` — one entry
//!    per session tarball per PLAN §3.4; the consumer side splits later.
//! 3. Returns the caller-provided `document_id` as the ingest id. Upstream's
//!    [`opendata_ingest::WriteHandle`] carries a durability watcher but no
//!    stable id, so we echo back `metadata.document_id` — the same string
//!    the consumer will key on downstream.
//!
//! `MinIO` / S3 endpoint + credentials come through `AWS_ENDPOINT_URL` /
//! `AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY` / `AWS_ALLOW_HTTP`.
//! Upstream calls `AmazonS3Builder::from_env()` internally (see
//! `common::storage::factory::create_object_store`), so we don't need to
//! pass creds explicitly — we just hand it `ObjectStoreConfig::Aws { region,
//! bucket }`.

#![allow(clippy::module_name_repetitions)]

use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use ingest::{Ingestor, IngestorConfig};
use prost::Message;

use crate::ingestor::{IngestError, IssueMetadata, RecallIngestor, SessionMetadata};

/// Prost-encoded wire form of [`SessionMetadata`].
///
/// Tags are stable across ingestor/consumer versions per PLAN §3.4. Field
/// names differ from [`SessionMetadata`] only in shape (`snake_case` on the
/// wire vs. Rust-idiomatic trailing underscore for `type_`).
#[derive(Clone, PartialEq, Message)]
struct SessionIngestMetadata {
    #[prost(string, tag = "1")]
    r#type: String,
    #[prost(string, tag = "2")]
    repo: String,
    #[prost(string, tag = "3")]
    source_id: String,
    #[prost(string, tag = "4")]
    document_id: String,
    #[prost(uint64, tag = "5")]
    ingestion_time_ms: u64,
}

impl From<&SessionMetadata> for SessionIngestMetadata {
    fn from(m: &SessionMetadata) -> Self {
        // `ingestion_time_ms` is i64 on our side (signed ms since epoch). The
        // handler always sets a positive value; clamp negatives to 0 defensively
        // rather than panicking or rejecting.
        let ingestion_time_ms = u64::try_from(m.ingestion_time_ms).unwrap_or(0);
        Self {
            r#type: m.type_.clone(),
            repo: m.repo.clone(),
            source_id: m.source_id.clone(),
            document_id: m.document_id.clone(),
            ingestion_time_ms,
        }
    }
}

/// Prost-encoded wire form for issue metadata. Tags 1..5 are intentionally
/// parallel to [`SessionIngestMetadata`]: consumers that only care about
/// `type` (tag 1), `repo` (tag 2), or `document_id` (tag 4) can share a
/// single decode path, while `source_id` (tag 3) carries the shape-specific
/// key each payload type uses (`<repo>#<issue_number>` for issues, the
/// session ULID for sessions). We pick a parallel prost message rather than
/// reusing `SessionIngestMetadata` so the `type` discriminant is fixed by
/// the struct definition (always `"issue"` here) and cannot be mislabeled
/// by a caller.
#[derive(Clone, PartialEq, Message)]
struct IssueIngestMetadata {
    #[prost(string, tag = "1")]
    r#type: String,
    #[prost(string, tag = "2")]
    repo: String,
    #[prost(string, tag = "3")]
    source_id: String,
    #[prost(string, tag = "4")]
    document_id: String,
    #[prost(uint64, tag = "5")]
    ingestion_time_ms: u64,
}

/// Production `RecallIngestor` backed by [`opendata_ingest::Ingestor`].
pub struct OpendataIngestor {
    inner: Ingestor,
    /// Default repo slug, stashed for diagnostics / future per-request
    /// override logic. The handler currently sets `metadata.repo` itself,
    /// so this is informational only today — keep it so the constructor
    /// matches PLAN §3.4's "ingestor knows its repo" framing.
    #[allow(dead_code)]
    repo_default: String,
}

impl OpendataIngestor {
    /// Build an ingestor that writes batches into `bucket` on the
    /// `AWS_ENDPOINT_URL`-configured S3 endpoint (`MinIO` in compose). The
    /// `region` is fixed to `us-east-1` because `MinIO` ignores it; real
    /// AWS deployments should set `AWS_REGION` via env and we could wire
    /// that here in a follow-up.
    ///
    /// # Errors
    ///
    /// Returns an error if the upstream object-store construction fails
    /// (e.g. `AmazonS3Builder::from_env()` rejects the credentials it
    /// finds, or the bucket name is invalid).
    pub fn new(bucket: &str, repo_default: String) -> anyhow::Result<Self> {
        let object_store =
            common::ObjectStoreConfig::Aws(common::storage::config::AwsObjectStoreConfig {
                region: std::env::var("AWS_REGION").unwrap_or_else(|_| "us-east-1".to_string()),
                bucket: bucket.to_string(),
            });
        // Defaults mostly match upstream; we pin `data_path_prefix` and
        // `manifest_path` to stable values scoped under `sessions/` so the
        // consumer (M1-5) reads from predictable keys.
        let config = IngestorConfig {
            object_store,
            data_path_prefix: "sessions/ingest".to_string(),
            manifest_path: "sessions/ingest/manifest".to_string(),
            flush_interval: std::time::Duration::from_millis(100),
            flush_size_bytes: 64 * 1024 * 1024,
            max_buffered_inputs: 1000,
            batch_compression: ingest::CompressionType::None,
        };
        let clock: Arc<dyn common::clock::Clock> = Arc::new(common::clock::SystemClock);
        let inner = Ingestor::new(config, clock)
            .map_err(|e| anyhow::anyhow!("opendata ingestor init failed: {e}"))?;
        Ok(Self {
            inner,
            repo_default,
        })
    }
}

#[async_trait]
impl RecallIngestor for OpendataIngestor {
    async fn ingest_session(
        &self,
        tarball: Bytes,
        metadata: SessionMetadata,
    ) -> Result<String, IngestError> {
        let proto = SessionIngestMetadata::from(&metadata);
        let mut buf = Vec::with_capacity(proto.encoded_len());
        // Prost encoding into a Vec<u8> only fails if the buffer is too
        // small, which can't happen with `Vec::with_capacity(encoded_len())`.
        proto
            .encode(&mut buf)
            .map_err(|e| IngestError::Backend(format!("prost encode: {e}")))?;
        let metadata_bytes = Bytes::from(buf);

        // One tarball per call — the consumer (PLAN §3.5) splits into
        // prompt/summary/log entries on the read side, not here.
        self.inner
            .ingest(vec![tarball], metadata_bytes)
            .await
            .map_err(|e| IngestError::Backend(format!("{e}")))?;

        // Upstream's `WriteHandle` carries a durability watcher but no
        // stable id. The caller-provided `document_id` IS the id the
        // consumer will read back from the prost metadata, so echo it.
        Ok(metadata.document_id)
    }

    async fn ingest_issue(
        &self,
        issue_json: Bytes,
        metadata: IssueMetadata,
    ) -> Result<String, IngestError> {
        // Unlike sessions (where the client supplies a session-level ULID),
        // the issue-poller producer never carries a per-document id on the
        // wire — we mint one here so the consumer has a stable key.
        let document_id = recall_schema::new_ulid();
        let source_id = format!("{}#{}", metadata.repo, metadata.issue_number);
        let proto = IssueIngestMetadata {
            r#type: "issue".into(),
            repo: metadata.repo.clone(),
            source_id,
            document_id: document_id.clone(),
            ingestion_time_ms: metadata.ingestion_time_ms,
        };
        let mut buf = Vec::with_capacity(proto.encoded_len());
        proto
            .encode(&mut buf)
            .map_err(|e| IngestError::Backend(format!("prost encode: {e}")))?;
        let metadata_bytes = Bytes::from(buf);

        // One normalized issue JSON document per call — the upstream
        // ingestor batches these into the same data path as sessions; the
        // consumer will demux by the `type` tag.
        self.inner
            .ingest(vec![issue_json], metadata_bytes)
            .await
            .map_err(|e| IngestError::Backend(format!("{e}")))?;

        Ok(document_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Construct an `OpendataIngestor` against stubbed AWS env vars. We
    /// don't exercise `ingest_session` here — that requires a live `MinIO`
    /// and is covered by the compose-smoke check in M1-7. This test just
    /// confirms the wiring (upstream `Ingestor::new` path) accepts our
    /// config shape under the env layout the compose file sets.
    ///
    /// `AmazonS3Builder::from_env()` is lazy about credential validation
    /// (no network call at build time), so this runs happily offline.
    #[tokio::test]
    async fn should_construct_opendata_ingestor_from_env() {
        // given
        // SAFETY: `set_var` is inherently process-global, but inside a
        // `#[tokio::test]` the setters and the constructor run on the same
        // current-thread runtime; no other test in this module touches
        // `AWS_*`. Upstream's `AmazonS3Builder::from_env()` is a one-shot
        // read of these at construction time.
        unsafe {
            std::env::set_var("AWS_ACCESS_KEY_ID", "minioadmin");
            std::env::set_var("AWS_SECRET_ACCESS_KEY", "minioadmin");
            std::env::set_var("AWS_ENDPOINT_URL", "http://localhost:9000");
            std::env::set_var("AWS_ALLOW_HTTP", "true");
        }

        // when
        let result = OpendataIngestor::new("test-bucket", "test/repo".to_string());

        // then
        assert!(result.is_ok(), "construction failed: {:?}", result.err());
    }
}
