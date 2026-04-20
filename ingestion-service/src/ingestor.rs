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
//! Keeping the trait narrow matches the `CLAUDE.md` "no speculative
//! abstractions" rule: the single concrete production impl is
//! `OpendataIngestor`, and `MockIngestor` is the only test double. M4-2b
//! extends the trait with a second method, `ingest_issue`, to carry
//! normalized GitHub-issue JSON alongside session tarballs — sessions and
//! issues share the same upstream batch path but carry different payloads
//! and metadata shapes, so two narrow methods beat one polymorphic one.

#![allow(clippy::module_name_repetitions)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bytes::Bytes;
use thiserror::Error;

/// Metadata attached to a single session `ingest()` call. Mirrors PLAN §3.4's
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

/// Metadata attached to a single issue `ingest()` call. Parallel to
/// [`SessionMetadata`]; we keep the two structs separate because the
/// `source_id` format differs (`<repo>#<issue_number>` for issues vs. the
/// session ULID for sessions) and because `type` is a fixed discriminant
/// per struct, not a free-form string. `ingestion_time_ms` is `u64` here
/// (millis since epoch) since it's always positive on the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueMetadata {
    pub repo: String,
    pub issue_number: u64,
    pub ingestion_time_ms: u64,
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
/// stored in axum `State`. Both methods line up with PLAN §3.4's
/// one-payload-per-call shape — the handler never batches.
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

    /// Submit a single normalized issue JSON payload + metadata for
    /// ingestion. Returns the freshly-minted `document_id` (a ULID) on
    /// success — unlike sessions (where the caller supplies the
    /// `session_id` and we reuse it), issue docs get a fresh ULID inside
    /// the ingestor impl because the producer never carries one on the
    /// wire.
    async fn ingest_issue(
        &self,
        issue_json: Bytes,
        metadata: IssueMetadata,
    ) -> Result<String, IngestError>;
}

/// In-memory ingestor for tests. Records every call it sees so test code
/// can assert on them; optionally returns `Err` to exercise the handler's
/// 5xx path. Separate failure toggles for session vs. issue calls so a
/// single test can assert one path errors while the other succeeds.
#[derive(Clone, Debug, Default)]
pub struct MockIngestor {
    inner: Arc<Mutex<MockInner>>,
}

#[derive(Debug, Default)]
struct MockInner {
    session_calls: Vec<(Bytes, SessionMetadata)>,
    issue_calls: Vec<(Bytes, IssueMetadata)>,
    fail_session_with: Option<String>,
    fail_issues_with: Option<String>,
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
        self.inner.lock().expect("mock lock").fail_session_with = Some(msg.into());
        self
    }

    /// Configure the mock to return `Err(Backend(msg))` on the next (and
    /// every subsequent) `ingest_issue` call. Used by the 5xx test for
    /// `/v1/issues`. Separate from [`fail_with`][Self::fail_with] so tests
    /// can exercise one path's failure without affecting the other.
    #[must_use]
    pub fn fail_issues_with(self, msg: impl Into<String>) -> Self {
        self.inner.lock().expect("mock lock").fail_issues_with = Some(msg.into());
        self
    }

    /// Snapshot of all `ingest_session` calls the mock has seen so far.
    #[must_use]
    pub fn calls(&self) -> Vec<(Bytes, SessionMetadata)> {
        self.inner.lock().expect("mock lock").session_calls.clone()
    }

    /// Snapshot of all `ingest_issue` calls the mock has seen so far.
    #[must_use]
    pub fn issue_calls(&self) -> Vec<(Bytes, IssueMetadata)> {
        self.inner.lock().expect("mock lock").issue_calls.clone()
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
        if let Some(msg) = inner.fail_session_with.clone() {
            return Err(IngestError::Backend(msg));
        }
        let doc_id = metadata.document_id.clone();
        inner.session_calls.push((tarball, metadata));
        Ok(doc_id)
    }

    async fn ingest_issue(
        &self,
        issue_json: Bytes,
        metadata: IssueMetadata,
    ) -> Result<String, IngestError> {
        let mut inner = self.inner.lock().expect("mock lock");
        if let Some(msg) = inner.fail_issues_with.clone() {
            return Err(IngestError::Backend(msg));
        }
        // Mint a fresh ULID to echo back — matches the real impl's contract.
        let doc_id = recall_schema::new_ulid();
        inner.issue_calls.push((issue_json, metadata));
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

    fn issue_meta() -> IssueMetadata {
        IssueMetadata {
            repo: "owner/repo".into(),
            issue_number: 42,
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

    #[tokio::test]
    async fn should_record_issue_calls_on_mock_ingestor() {
        // given
        let mock = MockIngestor::new();

        // when
        let doc_id = mock
            .ingest_issue(Bytes::from_static(b"{\"x\":1}"), issue_meta())
            .await
            .expect("ok");

        // then
        assert_eq!(doc_id.len(), 26, "mock mints a fresh ULID for issues");
        let calls = mock.issue_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(&calls[0].0[..], b"{\"x\":1}");
        assert_eq!(calls[0].1.repo, "owner/repo");
        assert_eq!(calls[0].1.issue_number, 42);
    }

    #[tokio::test]
    async fn should_return_err_when_mock_issue_is_configured_to_fail() {
        // given
        let mock = MockIngestor::new().fail_issues_with("kaboom");

        // when
        let err = mock
            .ingest_issue(Bytes::from_static(b"{}"), issue_meta())
            .await
            .expect_err("configured to fail");

        // then
        assert!(matches!(err, IngestError::Backend(ref s) if s == "kaboom"));
    }
}
