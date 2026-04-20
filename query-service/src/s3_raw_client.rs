//! S3 raw-document client for the secondary detail endpoints.
//!
//! `GET /v1/sessions/{id}` and `GET /v1/issues/{repo}/{number}` need to
//! stream the canonical JSON document the Consumer put to `recall-raw`
//! (see `consumer/src/writer.rs` step 1). This module exposes a narrow
//! client seam that fetches the full object bytes by key.
//!
//! ## Interaction with M3-4
//!
//! M3-4 (`recall/query-merge-rerank`) is in-flight in a parallel worktree
//! and will introduce an `S3ExcerptClient` trait for fetching *truncated*
//! summary excerpts at merge time. The two needs are distinct — excerpts
//! are capped to ~300 chars for result decoration, whereas secondary
//! endpoints stream the full document — but they talk to the same bucket.
//! When M3-4 lands, the Orchestrator will merge `S3ExcerptClient` and
//! `S3RawClient` into a single client (likely an `S3DocumentClient` with
//! `fetch_raw` + `fetch_excerpt` methods). Keeping both traits small and
//! orthogonal here makes that merge a mechanical rename rather than a
//! behavior change.
//!
//! ## Why a trait instead of a struct
//!
//! Single production impl ([`HttpS3RawClient`]) + one test impl
//! ([`MockS3RawClient`]) — same shape as [`crate::DdbSessionsClient`] and
//! [`crate::VectorSearchClient`]. CLAUDE.md discourages speculative
//! abstractions; this one is not speculative — the integration tests on
//! the sessions endpoint need a mock, and the Phase-1 compose stack
//! requires the real S3 SDK impl on `main`.

#![allow(clippy::module_name_repetitions)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use aws_config::{BehaviorVersion, Region};
use bytes::Bytes;
use thiserror::Error;

/// Errors surfaced by an [`S3RawClient`] impl.
#[derive(Debug, Error)]
pub enum S3Error {
    /// Requested object does not exist. The detail endpoints map this
    /// to a 404. Separate variant (not a generic Request error) so the
    /// handler can distinguish "session DDB row exists but its S3
    /// object is missing" (a consistency bug — 500) from "route hit but
    /// no backing data" (404).
    #[error("s3 object not found: {key}")]
    NotFound { key: String },
    /// Any other S3 error — network, auth, endpoint misconfig. Logged
    /// and returned to the handler as a 500.
    #[error("s3 get_object failed for key {key}: {source}")]
    Request {
        key: String,
        #[source]
        source: anyhow::Error,
    },
}

/// Narrow client trait for fetching the full raw document bytes from
/// the `recall-raw` bucket. `source_type / repo / source_id /
/// document_id` mirror the canonical key layout in
/// `consumer/src/writer.rs::Entry::s3_key`
/// (`{type}/{repo}/{source_id}/{document_id}.json`).
#[async_trait]
pub trait S3RawClient: Send + Sync {
    /// Fetch the full JSON bytes for a document. Caller is responsible
    /// for interpreting the body; for sessions, the Consumer writes the
    /// raw entry bytes (metadata + prompt + log + summary) as the
    /// document payload. For issues, the body is the normalized issue
    /// JSON.
    async fn fetch_raw_document(
        &self,
        source_type: &str,
        repo: &str,
        source_id: &str,
        document_id: &str,
    ) -> Result<Bytes, S3Error>;

    /// Fetch the full JSON bytes for a document by its already-assembled
    /// S3 key. Preferred when the caller already has a pre-built key
    /// (e.g. the `s3_key` attribute on a DDB issue row) — skips the
    /// `{type}/{repo}/{source_id}/{document_id}.json` reassembly.
    async fn fetch_raw_by_key(&self, key: &str) -> Result<Bytes, S3Error>;
}

/// Build the canonical S3 key per `PLAN.md` §3.5 and
/// `consumer/src/writer.rs::Entry::s3_key`.
///
/// Exposed as a free function so callers that already have a
/// `(source_type, repo, source_id, document_id)` 4-tuple can pre-build
/// the key once and reuse it.
#[must_use]
pub fn build_s3_key(source_type: &str, repo: &str, source_id: &str, document_id: &str) -> String {
    format!("{source_type}/{repo}/{source_id}/{document_id}.json")
}

/// Production impl — wraps `aws_sdk_s3::Client`. Talks to `MinIO` in
/// compose-local and real S3 in Phase 2 (same endpoint-URL override
/// pattern as the Consumer's S3 client).
pub struct HttpS3RawClient {
    client: aws_sdk_s3::Client,
    bucket: String,
}

impl std::fmt::Debug for HttpS3RawClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpS3RawClient")
            .field("bucket", &self.bucket)
            .field("client", &"<aws_sdk_s3::Client>")
            .finish()
    }
}

impl HttpS3RawClient {
    #[must_use]
    pub fn new(client: aws_sdk_s3::Client, bucket: impl Into<String>) -> Self {
        Self {
            client,
            bucket: bucket.into(),
        }
    }

    /// Build a client from process environment. Mirrors
    /// `consumer::writer::Writer::from_env` for the S3 half — same env
    /// vars (`RECALL_S3_ENDPOINT`, `RECALL_S3_BUCKET_RAW`) so one
    /// config seeds both services.
    ///
    /// # Errors
    /// Errors if `RECALL_S3_ENDPOINT` is unset / empty.
    pub async fn from_env() -> anyhow::Result<Self> {
        let endpoint = std::env::var("RECALL_S3_ENDPOINT").map_err(|_| {
            anyhow::anyhow!("RECALL_S3_ENDPOINT must be set (e.g. http://minio:9000)")
        })?;
        if endpoint.trim().is_empty() {
            anyhow::bail!("RECALL_S3_ENDPOINT must be a non-empty URL");
        }
        let bucket =
            std::env::var("RECALL_S3_BUCKET_RAW").unwrap_or_else(|_| "recall-raw".to_string());
        let region = std::env::var("AWS_REGION").unwrap_or_else(|_| "us-east-1".to_string());

        for key in ["AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY"] {
            if std::env::var(key).is_err() {
                anyhow::bail!("{key} must be set (dummy values are fine for local MinIO)");
            }
        }

        let shared = aws_config::defaults(BehaviorVersion::latest())
            .region(Region::new(region))
            .load()
            .await;
        let cfg = aws_sdk_s3::config::Builder::from(&shared)
            .endpoint_url(&endpoint)
            .force_path_style(true) // MinIO only serves path-style
            .build();
        let client = aws_sdk_s3::Client::from_conf(cfg);

        Ok(Self::new(client, bucket))
    }
}

#[async_trait]
impl S3RawClient for HttpS3RawClient {
    async fn fetch_raw_document(
        &self,
        source_type: &str,
        repo: &str,
        source_id: &str,
        document_id: &str,
    ) -> Result<Bytes, S3Error> {
        let key = build_s3_key(source_type, repo, source_id, document_id);
        self.fetch_raw_by_key(&key).await
    }

    async fn fetch_raw_by_key(&self, key: &str) -> Result<Bytes, S3Error> {
        let resp = self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(key)
            .send()
            .await;
        match resp {
            Ok(out) => {
                let body = out.body.collect().await.map_err(|e| S3Error::Request {
                    key: key.to_string(),
                    source: anyhow::Error::new(e),
                })?;
                Ok(body.into_bytes())
            }
            Err(sdk_err) => {
                // The SDK wraps service errors; `NoSuchKey` is the
                // canonical "object not found" shape on S3 / MinIO.
                let svc_err = sdk_err.into_service_error();
                if svc_err.is_no_such_key() {
                    Err(S3Error::NotFound {
                        key: key.to_string(),
                    })
                } else {
                    Err(S3Error::Request {
                        key: key.to_string(),
                        source: anyhow::Error::new(svc_err),
                    })
                }
            }
        }
    }
}

// ---------------- Mock ----------------

/// Recorded call against [`MockS3RawClient`]. Tests assert on `key` to
/// lock in key assembly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockS3Call {
    pub key: String,
}

/// In-memory S3 raw-document client for tests. Seeded with
/// `(key, bytes)` pairs; every `fetch_raw_document` call looks up by
/// assembled key and returns the seeded bytes or `S3Error::NotFound`.
#[derive(Clone, Debug, Default)]
pub struct MockS3RawClient {
    inner: Arc<Mutex<MockS3Inner>>,
}

#[derive(Debug, Default)]
struct MockS3Inner {
    calls: Vec<MockS3Call>,
    seeded: Vec<(String, Bytes)>,
    fail: Option<String>,
}

impl MockS3RawClient {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Seed the mock with a `(key, bytes)` pair. Multiple keys may be
    /// seeded; lookup is linear but bounded to the test's seed count.
    #[must_use]
    pub fn with_object(self, key: impl Into<String>, bytes: impl Into<Bytes>) -> Self {
        self.inner
            .lock()
            .expect("mock lock")
            .seeded
            .push((key.into(), bytes.into()));
        self
    }

    /// Configure the mock to fail every subsequent call with `msg`
    /// (mapped to [`S3Error::Request`]).
    #[must_use]
    pub fn fail(self, msg: impl Into<String>) -> Self {
        self.inner.lock().expect("mock lock").fail = Some(msg.into());
        self
    }

    #[must_use]
    pub fn calls(&self) -> Vec<MockS3Call> {
        self.inner.lock().expect("mock lock").calls.clone()
    }
}

#[async_trait]
impl S3RawClient for MockS3RawClient {
    async fn fetch_raw_document(
        &self,
        source_type: &str,
        repo: &str,
        source_id: &str,
        document_id: &str,
    ) -> Result<Bytes, S3Error> {
        let key = build_s3_key(source_type, repo, source_id, document_id);
        self.fetch_raw_by_key(&key).await
    }

    async fn fetch_raw_by_key(&self, key: &str) -> Result<Bytes, S3Error> {
        let mut inner = self.inner.lock().expect("mock lock");
        inner.calls.push(MockS3Call {
            key: key.to_string(),
        });
        if let Some(msg) = &inner.fail {
            return Err(S3Error::Request {
                key: key.to_string(),
                source: anyhow::anyhow!("{msg}"),
            });
        }
        match inner.seeded.iter().find(|(k, _)| k == key) {
            Some((_, b)) => Ok(b.clone()),
            None => Err(S3Error::NotFound {
                key: key.to_string(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_build_canonical_s3_key() {
        // given / when
        let key = build_s3_key(
            "session",
            "rodesai/pachyderm",
            "01JS_SESSION",
            "01JS_DOCUMENT",
        );

        // then
        assert_eq!(
            key,
            "session/rodesai/pachyderm/01JS_SESSION/01JS_DOCUMENT.json"
        );
    }

    #[tokio::test]
    async fn should_return_seeded_bytes_on_mock_hit() {
        // given
        let client = MockS3RawClient::new().with_object(
            "session/r/s/d.json",
            Bytes::from_static(b"{\"hello\":\"world\"}"),
        );

        // when
        let out = client
            .fetch_raw_document("session", "r", "s", "d")
            .await
            .expect("ok");

        // then
        assert_eq!(&out[..], b"{\"hello\":\"world\"}");
    }

    #[tokio::test]
    async fn should_return_not_found_on_missing_key() {
        // given
        let client = MockS3RawClient::new();

        // when
        let err = client
            .fetch_raw_document("session", "r", "s", "missing")
            .await
            .expect_err("must 404");

        // then
        assert!(matches!(err, S3Error::NotFound { .. }));
    }

    #[tokio::test]
    async fn should_return_request_error_when_configured_to_fail() {
        // given
        let client = MockS3RawClient::new().fail("boom");

        // when
        let err = client
            .fetch_raw_document("session", "r", "s", "d")
            .await
            .expect_err("must err");

        // then
        assert!(matches!(err, S3Error::Request { .. }));
    }

    #[tokio::test]
    async fn should_record_calls_on_mock() {
        // given
        let client = MockS3RawClient::new();

        // when
        let _ = client.fetch_raw_document("session", "r", "s", "d").await;

        // then
        let calls = client.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].key, "session/r/s/d.json");
    }
}
