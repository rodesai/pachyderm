//! `RecallIngestor` trait + in-process `MockIngestor`.
//!
//! The trait is the seam between the HTTP handlers and the real
//! `opendata_ingest::Ingestor`. It exists for two reasons:
//!
//! 1. Tests can exercise the full handler path without spinning up
//!    MinIO/SlateDB — a `MockIngestor` just records the calls it sees.
//! 2. The concrete `OpendataIngestor` wrapper can land as a one-file
//!    follow-up once the toolchain bump that unlocks `opendata-ingest`'s
//!    `edition = "2024"` requirement is in place. See the blocker in
//!    `state/blocked.md`.
//!
//! Keeping the trait narrow — one method, `ingest_session` — matches the
//! `CLAUDE.md` "no speculative abstractions" rule: the single concrete
//! production impl that will ship with it is `OpendataIngestor`, and the
//! test impl (`MockIngestor`) is the only other caller in the foreseeable
//! future.

#![allow(clippy::module_name_repetitions)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bytes::Bytes;
use thiserror::Error;

/// Metadata attached to a single `ingest()` call. Mirrors PLAN §3.4's
/// stateless-ingest `Metadata` item shape. Encoded to the wire form (the
/// upstream `opendata_ingest::queue::Metadata` payload) by the concrete
/// ingestor impl — the trait keeps it as a strongly-typed struct so tests
/// can assert against fields directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionMetadata {
    pub type_: String,
    pub repo: String,
    pub source_id: String,
    pub document_id: String,
    pub ingestion_time_ms: i64,
}

/// The single failure mode the handler surfaces: ingest failed for some
/// opaque reason. The handler logs the full error via `tracing` and returns
/// a generic 5xx; we never leak internal error strings to the client.
#[derive(Debug, Error)]
pub enum IngestError {
    #[error("ingestor backend failed: {0}")]
    Backend(String),
}

/// Seam between HTTP handlers and the real `opendata_ingest::Ingestor`.
///
/// `Send + Sync + 'static` is required so `Arc<dyn RecallIngestor>` can be
/// stored in axum `State`. The single method `ingest_session` lines up with
/// PLAN §3.4's one-tarball-per-call shape — the handler never batches.
#[async_trait]
pub trait RecallIngestor: Send + Sync + 'static {
    /// Submit a single session tarball + metadata for ingestion. Returns
    /// the assigned `document_id` on success (caller-provided inside
    /// `metadata`, but we echo it back so future impls can override).
    async fn ingest_session(
        &self,
        tarball: Bytes,
        metadata: SessionMetadata,
    ) -> Result<String, IngestError>;
}

/// In-memory ingestor for tests. Records every call it sees so test code
/// can assert on them; optionally returns `Err` to exercise the handler's
/// 5xx path.
#[derive(Clone, Debug, Default)]
pub struct MockIngestor {
    inner: Arc<Mutex<MockInner>>,
}

#[derive(Debug, Default)]
struct MockInner {
    calls: Vec<(Bytes, SessionMetadata)>,
    fail_with: Option<String>,
}

impl MockIngestor {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Configure the mock to return `Err(Backend(msg))` on the next (and
    /// every subsequent) `ingest_session` call. Used by the 5xx test.
    #[must_use]
    pub fn fail_with(self, msg: impl Into<String>) -> Self {
        self.inner.lock().expect("mock lock").fail_with = Some(msg.into());
        self
    }

    /// Snapshot of all calls the mock has seen so far.
    #[must_use]
    pub fn calls(&self) -> Vec<(Bytes, SessionMetadata)> {
        self.inner.lock().expect("mock lock").calls.clone()
    }
}

#[async_trait]
impl RecallIngestor for MockIngestor {
    async fn ingest_session(
        &self,
        tarball: Bytes,
        metadata: SessionMetadata,
    ) -> Result<String, IngestError> {
        let mut inner = self.inner.lock().expect("mock lock");
        if let Some(msg) = inner.fail_with.clone() {
            return Err(IngestError::Backend(msg));
        }
        let doc_id = metadata.document_id.clone();
        inner.calls.push((tarball, metadata));
        Ok(doc_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> SessionMetadata {
        SessionMetadata {
            type_: "session".into(),
            repo: "owner/repo".into(),
            source_id: "01JSC1W1RCHWATKPBQMPRNVF0B".into(),
            document_id: "01JSC1W1RCHWATKPBQMPRNVF0C".into(),
            ingestion_time_ms: 1_700_000_000_000,
        }
    }

    #[tokio::test]
    async fn should_record_calls_on_mock_ingestor() {
        // given
        let mock = MockIngestor::new();

        // when
        let doc_id = mock
            .ingest_session(Bytes::from_static(b"payload"), meta())
            .await
            .expect("ok");

        // then
        assert_eq!(doc_id, "01JSC1W1RCHWATKPBQMPRNVF0C");
        let calls = mock.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(&calls[0].0[..], b"payload");
    }

    #[tokio::test]
    async fn should_return_err_when_mock_is_configured_to_fail() {
        // given
        let mock = MockIngestor::new().fail_with("boom");

        // when
        let err = mock
            .ingest_session(Bytes::from_static(b"x"), meta())
            .await
            .expect_err("configured to fail");

        // then
        assert!(matches!(err, IngestError::Backend(ref s) if s == "boom"));
    }
}
