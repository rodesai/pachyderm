//! S3 excerpt client — fetches the small `summary` snippet that decorates
//! `POST /v1/context` results per PLAN §3.6 step 4 ("Decorate with excerpts
//! from S3 — pre-fetched summaries are small enough to fetch synchronously").
//!
//! ## Wire contract
//!
//! The Consumer's writer (see `consumer/src/writer.rs::Entry::s3_key`) puts
//! one object per ingested document under
//! `{type}/{repo}/{source_id}/{document_id}.json`. The body is the raw
//! document the ingestion service handed in. For session summaries that's
//! the `summary.md` body; for issues it's the canonical issue JSON.
//!
//! This client treats the body as JSON and pulls the `summary` field if
//! present, otherwise falls back to the entire body. Either way the result
//! is truncated to [`EXCERPT_MAX_CHARS`] so the response payload stays
//! bounded — PLAN §3.6 calls these out as "small enough to fetch
//! synchronously" but we still don't want a single oversized log to bloat
//! the JSON response.
//!
//! ## Trait seam
//!
//! [`S3ExcerptClient`] is the seam exercised by [`crate::routes::post_context`].
//! [`HttpS3ExcerptClient`] is the production impl (an `aws_sdk_s3::Client`
//! wrapper, named `Http*` for naming-consistency with
//! [`crate::HttpVectorSearchClient`] and [`crate::HttpDdbClient`]).
//! [`MockS3ExcerptClient`] backs the tests so nothing in the test path
//! touches a real bucket.

#![allow(clippy::module_name_repetitions)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use aws_config::{BehaviorVersion, Region};
use aws_sdk_s3::error::SdkError;
use aws_sdk_s3::operation::get_object::GetObjectError;
use thiserror::Error;

/// Maximum length of an excerpt, in chars (NOT bytes — preserved for UTF-8
/// safety). The PLAN target is "first ~300 chars of the summary field"; we
/// anchor on 300 so the contract is testable.
pub const EXCERPT_MAX_CHARS: usize = 300;

/// Errors surfaced by an [`S3ExcerptClient`] impl. Network-level / SDK
/// failures and JSON-decoding failures both flow through `Fetch` — the
/// caller logs and falls back to an empty excerpt rather than failing the
/// whole `/v1/context` request.
#[derive(Debug, Error)]
pub enum ExcerptError {
    /// `GetObject` failed for transport / SDK reasons. The handler logs and
    /// degrades to an empty excerpt rather than 500-ing.
    #[error("s3 get_object on {key} failed: {source}")]
    Fetch {
        key: String,
        #[source]
        source: anyhow::Error,
    },
    /// Body bytes were not valid UTF-8. Treated as soft failure by the
    /// handler — the doc is still surfaced, just without an excerpt.
    #[error("s3 object {key} body is not valid UTF-8: {source}")]
    BodyDecode {
        key: String,
        #[source]
        source: anyhow::Error,
    },
}

/// Client seam for fetching excerpt text from S3.
///
/// Returns `Ok(None)` when the object is genuinely missing (`NoSuchKey`) so
/// the handler can distinguish "doc has no excerpt yet" from "S3 is down"
/// without inspecting an error string. Other failures surface as
/// [`ExcerptError`] for the handler to log + degrade.
#[async_trait]
pub trait S3ExcerptClient: Send + Sync {
    async fn fetch_excerpt(
        &self,
        source_type: &str,
        repo: &str,
        source_id: &str,
        document_id: &str,
    ) -> Result<Option<String>, ExcerptError>;
}

/// Production impl. The `Http` prefix matches the naming used by
/// [`crate::HttpVectorSearchClient`] and [`crate::HttpDdbClient`] — it's
/// not literally a reqwest HTTP client but rather an SDK client wrapper, the
/// same shape as the consumer's `Writer.s3` field.
pub struct HttpS3ExcerptClient {
    client: aws_sdk_s3::Client,
    bucket: String,
}

impl std::fmt::Debug for HttpS3ExcerptClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpS3ExcerptClient")
            .field("bucket", &self.bucket)
            .field("client", &"<aws_sdk_s3::Client>")
            .finish()
    }
}

impl HttpS3ExcerptClient {
    /// Construct from a pre-built S3 client + bucket name. Exposed for
    /// composition / tests that wire a pre-configured client.
    pub fn new(client: aws_sdk_s3::Client, bucket: impl Into<String>) -> Self {
        Self {
            client,
            bucket: bucket.into(),
        }
    }

    /// Build from process environment. Mirrors `consumer::writer::Writer::from_env`
    /// for the S3 half — same env vars (`RECALL_S3_ENDPOINT`,
    /// `RECALL_S3_BUCKET_RAW`) so one config seeds both services.
    ///
    /// # Errors
    /// Errors if `RECALL_S3_ENDPOINT` is unset / empty or if the SDK config
    /// build fails.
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

        // Same fail-fast creds check as the consumer — the SDK otherwise
        // retries credentials discovery for ~60s on a misconfig.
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
            .force_path_style(true) // MinIO only serves path-style; harmless for real S3.
            .build();
        let client = aws_sdk_s3::Client::from_conf(cfg);
        Ok(Self::new(client, bucket))
    }

    /// Build the canonical S3 key for an entry. Mirrors
    /// `consumer/src/writer.rs::Entry::s3_key` exactly — the contract per
    /// PLAN §3.5 is `{type}/{repo}/{source_id}/{document_id}.json`. We
    /// duplicate the literal here rather than depending on the consumer
    /// crate (the schema is stable; a cross-crate dep is heavier than the
    /// duplication).
    #[must_use]
    pub fn build_key(source_type: &str, repo: &str, source_id: &str, document_id: &str) -> String {
        format!("{source_type}/{repo}/{source_id}/{document_id}.json")
    }
}

#[async_trait]
impl S3ExcerptClient for HttpS3ExcerptClient {
    async fn fetch_excerpt(
        &self,
        source_type: &str,
        repo: &str,
        source_id: &str,
        document_id: &str,
    ) -> Result<Option<String>, ExcerptError> {
        let key = Self::build_key(source_type, repo, source_id, document_id);
        let resp = self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(&key)
            .send()
            .await;

        let object = match resp {
            Ok(o) => o,
            Err(SdkError::ServiceError(err))
                if matches!(err.err(), GetObjectError::NoSuchKey(_)) =>
            {
                // Doc not in S3 (yet) — distinct from a transient failure;
                // the handler treats `None` as "no excerpt" without logging
                // a warn. PLAN §3.6 doesn't require an excerpt for every
                // hit (the response field is a `String`, empty is valid).
                return Ok(None);
            }
            Err(e) => {
                return Err(ExcerptError::Fetch {
                    key,
                    source: anyhow::Error::new(e),
                });
            }
        };

        let bytes = object
            .body
            .collect()
            .await
            .map_err(|e| ExcerptError::Fetch {
                key: key.clone(),
                source: anyhow::Error::new(e),
            })?
            .into_bytes();
        let body = std::str::from_utf8(&bytes).map_err(|e| ExcerptError::BodyDecode {
            key: key.clone(),
            source: anyhow::Error::new(e),
        })?;

        Ok(Some(extract_excerpt(body, EXCERPT_MAX_CHARS)))
    }
}

/// Pull the excerpt text out of an object body.
///
/// Strategy:
/// 1. Try to parse as JSON; if successful AND the top-level value is an
///    object with a string `summary` field, use that.
/// 2. Otherwise fall back to the raw body.
///
/// Truncate the chosen text to `max_chars` characters (NOT bytes — char
/// boundaries are respected so the result is always valid UTF-8).
pub(crate) fn extract_excerpt(body: &str, max_chars: usize) -> String {
    let chosen: String = if let Some(s) = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .as_ref()
        .and_then(|v| v.as_object())
        .and_then(|o| o.get("summary"))
        .and_then(|v| v.as_str())
    {
        s.to_string()
    } else {
        body.to_string()
    };

    truncate_chars(&chosen, max_chars)
}

/// Truncate to at most `max_chars` characters, preserving UTF-8 boundaries.
fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        s.chars().take(max_chars).collect()
    }
}

// ---------------- Mock ----------------

/// One recorded call captured by [`MockS3ExcerptClient`] for assertions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockExcerptCall {
    pub source_type: String,
    pub repo: String,
    pub source_id: String,
    pub document_id: String,
}

/// In-memory client for tests. Configurable per-key responses + a global
/// failure mode.
#[derive(Clone, Default)]
pub struct MockS3ExcerptClient {
    inner: Arc<Mutex<MockInner>>,
}

#[derive(Default)]
struct MockInner {
    /// Map keyed by the canonical S3 key (built via
    /// [`HttpS3ExcerptClient::build_key`]) — body string per key.
    bodies: HashMap<String, String>,
    /// Optional override for what `fetch_excerpt` returns by document id —
    /// `Ok(Some(...))`, `Ok(None)` (`NoSuchKey`), or `Err(...)`. Takes
    /// precedence over `bodies` so tests don't have to maintain both.
    overrides: HashMap<String, MockOutcome>,
    /// Global failure mode — applies to any key not matched by `overrides`
    /// or `bodies`.
    fail_all: Option<String>,
    calls: Vec<MockExcerptCall>,
}

enum MockOutcome {
    Ok(Option<String>),
    Err(String),
}

impl std::fmt::Debug for MockS3ExcerptClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MockS3ExcerptClient")
            .field("client", &"<mock>")
            .finish()
    }
}

impl MockS3ExcerptClient {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Seed the mock with a body for a specific key. The mock will JSON-
    /// or-raw-decode it just like the real impl.
    #[must_use]
    pub fn with_body(
        self,
        source_type: &str,
        repo: &str,
        source_id: &str,
        document_id: &str,
        body: impl Into<String>,
    ) -> Self {
        let key = HttpS3ExcerptClient::build_key(source_type, repo, source_id, document_id);
        self.inner
            .lock()
            .expect("mock lock")
            .bodies
            .insert(key, body.into());
        self
    }

    /// Configure the mock to return `excerpt` (or `None` for `NoSuchKey`)
    /// for a given `document_id`. Bypasses body decoding.
    #[must_use]
    pub fn with_excerpt(self, document_id: &str, excerpt: Option<String>) -> Self {
        self.inner
            .lock()
            .expect("mock lock")
            .overrides
            .insert(document_id.into(), MockOutcome::Ok(excerpt));
        self
    }

    /// Configure the mock to fail on a specific `document_id`.
    #[must_use]
    pub fn fail_for(self, document_id: &str, msg: impl Into<String>) -> Self {
        self.inner
            .lock()
            .expect("mock lock")
            .overrides
            .insert(document_id.into(), MockOutcome::Err(msg.into()));
        self
    }

    /// Configure the mock so every unmatched fetch fails.
    #[must_use]
    pub fn fail_all(self, msg: impl Into<String>) -> Self {
        self.inner.lock().expect("mock lock").fail_all = Some(msg.into());
        self
    }

    #[must_use]
    pub fn calls(&self) -> Vec<MockExcerptCall> {
        self.inner.lock().expect("mock lock").calls.clone()
    }
}

#[async_trait]
impl S3ExcerptClient for MockS3ExcerptClient {
    async fn fetch_excerpt(
        &self,
        source_type: &str,
        repo: &str,
        source_id: &str,
        document_id: &str,
    ) -> Result<Option<String>, ExcerptError> {
        let mut inner = self.inner.lock().expect("mock lock");
        inner.calls.push(MockExcerptCall {
            source_type: source_type.into(),
            repo: repo.into(),
            source_id: source_id.into(),
            document_id: document_id.into(),
        });
        if let Some(outcome) = inner.overrides.get(document_id) {
            return match outcome {
                MockOutcome::Ok(s) => Ok(s.clone()),
                MockOutcome::Err(msg) => Err(ExcerptError::Fetch {
                    key: HttpS3ExcerptClient::build_key(source_type, repo, source_id, document_id),
                    source: anyhow::anyhow!("{msg}"),
                }),
            };
        }
        let key = HttpS3ExcerptClient::build_key(source_type, repo, source_id, document_id);
        if let Some(body) = inner.bodies.get(&key) {
            return Ok(Some(extract_excerpt(body, EXCERPT_MAX_CHARS)));
        }
        if let Some(msg) = &inner.fail_all {
            return Err(ExcerptError::Fetch {
                key,
                source: anyhow::anyhow!("{msg}"),
            });
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_build_canonical_s3_key() {
        // given/when
        let k = HttpS3ExcerptClient::build_key(
            "session_summary",
            "rodesai/pachyderm",
            "01JS_SESSION",
            "doc0",
        );
        // then — must match the format in consumer/src/writer.rs::Entry::s3_key.
        assert_eq!(
            k,
            "session_summary/rodesai/pachyderm/01JS_SESSION/doc0.json"
        );
    }

    #[test]
    fn should_extract_summary_field_from_json_doc() {
        // given — a JSON body shaped like a session summary doc.
        let body = serde_json::json!({
            "summary": "We added a chunker for token-windowed splitting of session logs.",
            "metadata": {"unrelated": true}
        })
        .to_string();

        // when
        let excerpt = extract_excerpt(&body, EXCERPT_MAX_CHARS);

        // then — pulls just the summary string.
        assert_eq!(
            excerpt,
            "We added a chunker for token-windowed splitting of session logs."
        );
    }

    #[test]
    fn should_fall_back_to_raw_body_when_no_summary_field() {
        // given — JSON without a `summary` field.
        let body = serde_json::json!({"other": "field"}).to_string();

        // when
        let excerpt = extract_excerpt(&body, EXCERPT_MAX_CHARS);

        // then — returns the raw body verbatim.
        assert_eq!(excerpt, body);
    }

    #[test]
    fn should_fall_back_to_raw_body_when_not_valid_json() {
        // given — plain markdown body.
        let body = "# Summary\n\nIt is what it is.";

        // when
        let excerpt = extract_excerpt(body, EXCERPT_MAX_CHARS);

        // then
        assert_eq!(excerpt, body);
    }

    #[test]
    fn should_truncate_excerpt_to_configured_length() {
        // given — a body longer than 10 chars.
        let body = "abcdefghijKLMNOPQRST";

        // when — truncate to 10.
        let excerpt = extract_excerpt(body, 10);

        // then
        assert_eq!(excerpt.chars().count(), 10);
        assert_eq!(excerpt, "abcdefghij");
    }

    #[test]
    fn should_truncate_at_char_boundary_for_multibyte() {
        // given — 4-char string with multi-byte chars.
        let body = "héllo";

        // when — truncate to 3 chars.
        let excerpt = extract_excerpt(body, 3);

        // then — must be valid UTF-8, 3 chars, not split mid-codepoint.
        assert_eq!(excerpt.chars().count(), 3);
        assert_eq!(excerpt, "hél");
    }

    #[tokio::test]
    async fn should_return_none_on_nosuchkey() {
        // given — mock with no body seeded for the key under test.
        let client = MockS3ExcerptClient::new();

        // when
        let out = client
            .fetch_excerpt("session_summary", "rodesai/pachyderm", "01JS_X", "doc0")
            .await
            .expect("ok");

        // then — None signals NoSuchKey to the handler.
        assert!(out.is_none());
    }

    #[tokio::test]
    async fn should_return_excerpt_when_body_seeded() {
        // given
        let body = serde_json::json!({"summary": "the chunker bug"}).to_string();
        let client = MockS3ExcerptClient::new().with_body(
            "session_summary",
            "rodesai/pachyderm",
            "01JS_X",
            "doc0",
            body,
        );

        // when
        let out = client
            .fetch_excerpt("session_summary", "rodesai/pachyderm", "01JS_X", "doc0")
            .await
            .expect("ok");

        // then
        assert_eq!(out.as_deref(), Some("the chunker bug"));
    }

    #[tokio::test]
    async fn should_record_fetch_calls_on_mock() {
        // given
        let client = MockS3ExcerptClient::new();

        // when
        let _ = client
            .fetch_excerpt("session_summary", "r/x", "01JS", "doc0")
            .await;

        // then
        let calls = client.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].source_type, "session_summary");
        assert_eq!(calls[0].repo, "r/x");
        assert_eq!(calls[0].source_id, "01JS");
        assert_eq!(calls[0].document_id, "doc0");
    }

    #[tokio::test]
    async fn should_propagate_failure_when_fail_for_configured() {
        // given
        let client = MockS3ExcerptClient::new().fail_for("doc-bad", "boom");

        // when
        let err = client
            .fetch_excerpt("session_summary", "r/x", "01JS", "doc-bad")
            .await
            .expect_err("must fail");

        // then
        assert!(matches!(err, ExcerptError::Fetch { .. }));
    }
}
