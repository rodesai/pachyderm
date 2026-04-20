//! Writer — S3 `put_object` + `DynamoDB` `put_item` for one processed [`Entry`].
//!
//! M1-5 scope: linear S3 → DDB → return. No exactly-once (M2-5 lands the
//! `last_ingest_sequence` + restart path); no embedding or vector upsert
//! (M2-3). Transient failures propagate to the runner, which treats them
//! as fatal — the batch isn't acked so a retry re-reads the same entry.
//!
//! ## Trait seam
//!
//! [`EntryWriter`] exists so the runner's `process_batch` can be exercised
//! against [`MockWriter`] in tests (records writes, supports injected
//! errors) without spinning up `MinIO` + DynamoDB-Local. The production impl
//! is the concrete [`Writer`] struct below — same "one real impl, one
//! test impl" pattern as `RecallIngestor` in `ingestion-service`.

#![allow(clippy::module_name_repetitions)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use aws_config::{BehaviorVersion, Region};
use aws_sdk_dynamodb::types::AttributeValue;
use aws_sdk_s3::primitives::ByteStream;
use bytes::Bytes;
use thiserror::Error;

use recall_schema::SessionMetadata;

/// Errors the writer can surface.
#[derive(Debug, Error)]
pub enum WriteError {
    #[error("s3 put_object failed (key={key}): {source}")]
    S3 {
        key: String,
        #[source]
        source: anyhow::Error,
    },
    #[error("dynamodb put_item failed (table={table}, session_id={session_id}): {source}")]
    Ddb {
        table: String,
        session_id: String,
        #[source]
        source: anyhow::Error,
    },
}

/// A single per-entry processed payload.
///
/// Mirrors the task brief: `{session_metadata, raw_bytes, document_id}`.
/// `session_metadata` is the already-validated recall-schema struct —
/// validation happened at ingest time, we trust it here.
#[derive(Clone, Debug)]
pub struct Entry {
    pub session_metadata: SessionMetadata,
    pub document_id: String,
    pub raw_bytes: Bytes,
    /// The discriminator from the per-batch prost metadata (PLAN §3.5:
    /// `session` vs `issue`). Used as the leading path segment in the
    /// S3 key. Defaulted to `"session"` by the runner for M1-5.
    pub source_type: String,
}

impl Entry {
    /// Build the canonical S3 key per PLAN §3.5:
    /// `{type}/{repo}/{source_id}/{document_id}.json`.
    ///
    /// `source_id` is `session_metadata.session_id` for sessions. We use
    /// that field name rather than the more generic `source_id` so the
    /// type check matches the recall-schema struct the ingester hands us.
    #[must_use]
    pub fn s3_key(&self) -> String {
        format!(
            "{}/{}/{}/{}.json",
            self.source_type,
            self.session_metadata.repo,
            self.session_metadata.session_id,
            self.document_id,
        )
    }

    /// S3 prefix (`{type}/{repo}/{session_id}/`) stored in the DDB row so
    /// the Query Service can list all entries for a session.
    #[must_use]
    pub fn s3_prefix(&self) -> String {
        format!(
            "{}/{}/{}/",
            self.source_type, self.session_metadata.repo, self.session_metadata.session_id,
        )
    }
}

/// Writer trait — seam between the runner's `process_batch` and the AWS
/// SDK calls. Single production impl ([`Writer`]) + a test impl
/// ([`MockWriter`]).
#[async_trait]
pub trait EntryWriter: Send + Sync {
    async fn process_entry(&self, entry: &Entry) -> Result<(), WriteError>;
}

/// Production writer — talks to `MinIO` (via the S3 SDK) and `DynamoDB`
/// Local. Endpoint URLs are injected via [`Writer::from_env`].
#[derive(Clone, Debug)]
pub struct Writer {
    s3: aws_sdk_s3::Client,
    s3_raw_bucket: String,
    ddb: aws_sdk_dynamodb::Client,
    ddb_sessions_table: String,
}

impl Writer {
    /// Construct a [`Writer`] from the process environment.
    ///
    /// Reads:
    /// - `RECALL_S3_ENDPOINT` — custom endpoint for `MinIO` (required).
    /// - `RECALL_S3_BUCKET_RAW` — raw-docs bucket (default `recall-raw`).
    /// - `RECALL_DDB_ENDPOINT` — custom endpoint for DynamoDB-Local (required).
    /// - `RECALL_DDB_SESSIONS_TABLE` — table name (default `recall_sessions`).
    /// - `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` — creds (must be set;
    ///   dummy values are fine for local MinIO/DDB-Local).
    /// - `AWS_REGION` — optional; defaults to `us-east-1` which `MinIO` and
    ///   DynamoDB-Local both accept as the region of last resort.
    ///
    /// # Errors
    /// Returns an error if a required env var is missing or the SDK config
    /// fails to build. Does NOT attempt network I/O here — misconfigured
    /// endpoints surface on the first `process_entry` call.
    pub async fn from_env() -> anyhow::Result<Self> {
        let s3_endpoint = std::env::var("RECALL_S3_ENDPOINT").map_err(|_| {
            anyhow::anyhow!("RECALL_S3_ENDPOINT must be set (e.g. http://minio:9000)")
        })?;
        let s3_raw_bucket =
            std::env::var("RECALL_S3_BUCKET_RAW").unwrap_or_else(|_| "recall-raw".to_string());
        let ddb_endpoint = std::env::var("RECALL_DDB_ENDPOINT").map_err(|_| {
            anyhow::anyhow!("RECALL_DDB_ENDPOINT must be set (e.g. http://dynamodb:8000)")
        })?;
        let ddb_sessions_table = std::env::var("RECALL_DDB_SESSIONS_TABLE")
            .unwrap_or_else(|_| "recall_sessions".to_string());
        let region = std::env::var("AWS_REGION").unwrap_or_else(|_| "us-east-1".to_string());

        // Fail fast on missing creds — the SDK otherwise retries credentials
        // discovery (IMDS/SSO/etc.) for ~60s which is a painful diagnostic.
        for key in ["AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY"] {
            if std::env::var(key).is_err() {
                anyhow::bail!(
                    "{key} must be set (dummy values are fine for local MinIO/DDB-Local)"
                );
            }
        }

        let shared = aws_config::defaults(BehaviorVersion::latest())
            .region(Region::new(region))
            .load()
            .await;

        let s3_cfg = aws_sdk_s3::config::Builder::from(&shared)
            .endpoint_url(&s3_endpoint)
            .force_path_style(true) // MinIO only serves path-style
            .build();
        let s3 = aws_sdk_s3::Client::from_conf(s3_cfg);

        let ddb_cfg = aws_sdk_dynamodb::config::Builder::from(&shared)
            .endpoint_url(&ddb_endpoint)
            .build();
        let ddb = aws_sdk_dynamodb::Client::from_conf(ddb_cfg);

        Ok(Self {
            s3,
            s3_raw_bucket,
            ddb,
            ddb_sessions_table,
        })
    }

    /// Construct a [`Writer`] from pre-built SDK clients. Exposed for
    /// composition from callers that already have configured clients (not
    /// used by tests — those drive [`MockWriter`] instead).
    #[must_use]
    pub fn new(
        s3: aws_sdk_s3::Client,
        s3_raw_bucket: impl Into<String>,
        ddb: aws_sdk_dynamodb::Client,
        ddb_sessions_table: impl Into<String>,
    ) -> Self {
        Self {
            s3,
            s3_raw_bucket: s3_raw_bucket.into(),
            ddb,
            ddb_sessions_table: ddb_sessions_table.into(),
        }
    }
}

#[async_trait]
impl EntryWriter for Writer {
    async fn process_entry(&self, entry: &Entry) -> Result<(), WriteError> {
        let key = entry.s3_key();

        // Step 1 — S3 put_object. Must precede DDB so the canonical
        // pointer (DDB) never references a missing object. PLAN §3.5
        // notes this ordering constraint.
        self.s3
            .put_object()
            .bucket(&self.s3_raw_bucket)
            .key(&key)
            .body(ByteStream::from(entry.raw_bytes.clone()))
            .send()
            .await
            .map_err(|e| WriteError::S3 {
                key: key.clone(),
                source: anyhow::Error::from(e),
            })?;

        // Step 2 — DDB put_item. Minimal row per task brief:
        // session_id, repo, s3_prefix, commit_shas, started_at, finished_at, tags.
        let sm = &entry.session_metadata;
        let mut item = std::collections::HashMap::new();
        item.insert(
            "session_id".to_string(),
            AttributeValue::S(sm.session_id.clone()),
        );
        item.insert("repo".to_string(), AttributeValue::S(sm.repo.clone()));
        item.insert(
            "s3_prefix".to_string(),
            AttributeValue::S(entry.s3_prefix()),
        );
        // DDB string-sets reject empty sets — represent `commit_shas` as a
        // list for consistency regardless of length. Query-service reads
        // the list form; GSI on `commit_sha` is M2-4 and will fan out
        // separately.
        item.insert(
            "commit_shas".to_string(),
            AttributeValue::L(
                sm.commit_shas
                    .iter()
                    .map(|c| AttributeValue::S(c.clone()))
                    .collect(),
            ),
        );
        item.insert(
            "started_at".to_string(),
            AttributeValue::S(sm.started_at.clone()),
        );
        if let Some(ref finished) = sm.finished_at {
            item.insert(
                "finished_at".to_string(),
                AttributeValue::S(finished.clone()),
            );
        }
        item.insert(
            "tags".to_string(),
            AttributeValue::L(
                sm.tags
                    .iter()
                    .map(|t| AttributeValue::S(t.clone()))
                    .collect(),
            ),
        );

        self.ddb
            .put_item()
            .table_name(&self.ddb_sessions_table)
            .set_item(Some(item))
            .send()
            .await
            .map_err(|e| WriteError::Ddb {
                table: self.ddb_sessions_table.clone(),
                session_id: sm.session_id.clone(),
                source: anyhow::Error::from(e),
            })?;

        Ok(())
    }
}

/// In-memory writer for tests. Records every `process_entry` call it sees
/// and supports returning configured errors to exercise the runner's
/// failure paths.
#[derive(Clone, Debug, Default)]
pub struct MockWriter {
    inner: Arc<Mutex<MockInner>>,
}

#[derive(Debug, Default)]
struct MockInner {
    calls: Vec<MockCall>,
    /// When `Some`, every subsequent `process_entry` returns an S3
    /// error with this key.
    s3_fail: Option<String>,
    /// When `Some`, the DDB step returns an error with this `session_id`.
    ddb_fail: Option<String>,
}

/// Recorded invocation of `MockWriter::process_entry`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockCall {
    pub s3_key: String,
    pub session_id: String,
    pub document_id: String,
    pub raw_bytes: Bytes,
    pub did_s3: bool,
    pub did_ddb: bool,
}

impl MockWriter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Configure the mock so the S3 step fails with the given key on every
    /// `process_entry` call.
    #[must_use]
    pub fn fail_s3(self, key: impl Into<String>) -> Self {
        self.inner.lock().expect("mock lock").s3_fail = Some(key.into());
        self
    }

    /// Configure the mock so the S3 step succeeds but the DDB step fails.
    #[must_use]
    pub fn fail_ddb(self, session_id: impl Into<String>) -> Self {
        self.inner.lock().expect("mock lock").ddb_fail = Some(session_id.into());
        self
    }

    /// Snapshot of all recorded calls, in invocation order.
    #[must_use]
    pub fn calls(&self) -> Vec<MockCall> {
        self.inner.lock().expect("mock lock").calls.clone()
    }
}

#[async_trait]
impl EntryWriter for MockWriter {
    async fn process_entry(&self, entry: &Entry) -> Result<(), WriteError> {
        let s3_key = entry.s3_key();
        let session_id = entry.session_metadata.session_id.clone();
        let document_id = entry.document_id.clone();

        // We build the call record as we go so tests can assert ordering
        // (S3-first) from the partial state recorded on failure.
        let mut call = MockCall {
            s3_key: s3_key.clone(),
            session_id: session_id.clone(),
            document_id,
            raw_bytes: entry.raw_bytes.clone(),
            did_s3: false,
            did_ddb: false,
        };

        // Step 1 — S3.
        {
            let inner = self.inner.lock().expect("mock lock");
            if inner.s3_fail.is_some() {
                drop(inner);
                self.inner
                    .lock()
                    .expect("mock lock")
                    .calls
                    .push(call.clone());
                return Err(WriteError::S3 {
                    key: s3_key,
                    source: anyhow::anyhow!("mock s3 failure"),
                });
            }
        }
        call.did_s3 = true;

        // Step 2 — DDB.
        {
            let inner = self.inner.lock().expect("mock lock");
            if inner.ddb_fail.is_some() {
                drop(inner);
                self.inner
                    .lock()
                    .expect("mock lock")
                    .calls
                    .push(call.clone());
                return Err(WriteError::Ddb {
                    table: "mock".to_string(),
                    session_id,
                    source: anyhow::anyhow!("mock ddb failure"),
                });
            }
        }
        call.did_ddb = true;

        self.inner.lock().expect("mock lock").calls.push(call);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(session_id: &str, commits: &[&str]) -> SessionMetadata {
        SessionMetadata {
            session_id: session_id.into(),
            schema_version: 1,
            agent: "claude-code".into(),
            model: "claude-opus-4-7".into(),
            started_at: "2026-04-19T22:00:00Z".into(),
            finished_at: Some("2026-04-19T23:00:00Z".into()),
            commit_shas: commits.iter().map(|s| (*s).to_string()).collect(),
            parent_session_id: None,
            repo: "rodesai/pachyderm".into(),
            branch: "main".into(),
            tags: vec!["worker-3".into()],
            ingested: false,
        }
    }

    fn entry(session_id: &str, document_id: &str, raw: &[u8]) -> Entry {
        Entry {
            session_metadata: meta(session_id, &["abc1234", "def5678"]),
            document_id: document_id.into(),
            raw_bytes: Bytes::copy_from_slice(raw),
            source_type: "session".into(),
        }
    }

    #[test]
    fn should_build_s3_key_from_session_metadata() {
        // given
        let e = entry(
            "01JSCF3W3RCXMSRKNPMQR4T5VF",
            "01JSCF3W3RCXMSRKNPMQR4T5VG",
            b"x",
        );

        // when / then
        assert_eq!(
            e.s3_key(),
            "session/rodesai/pachyderm/01JSCF3W3RCXMSRKNPMQR4T5VF/01JSCF3W3RCXMSRKNPMQR4T5VG.json"
        );
        assert_eq!(
            e.s3_prefix(),
            "session/rodesai/pachyderm/01JSCF3W3RCXMSRKNPMQR4T5VF/"
        );
    }

    #[tokio::test]
    async fn should_record_call_on_mock_writer_success() {
        // given
        let mock = MockWriter::new();
        let e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc1", b"payload");

        // when
        mock.process_entry(&e).await.expect("ok");

        // then
        let calls = mock.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].did_s3 && calls[0].did_ddb);
        assert_eq!(calls[0].session_id, "01JSCF3W3RCXMSRKNPMQR4T5VF");
        assert_eq!(calls[0].document_id, "doc1");
    }

    #[tokio::test]
    async fn should_return_s3_error_when_configured() {
        // given
        let mock = MockWriter::new().fail_s3("any-key");
        let e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc1", b"payload");

        // when
        let err = mock.process_entry(&e).await.expect_err("s3 fails");

        // then
        assert!(matches!(err, WriteError::S3 { .. }), "unexpected: {err:?}");
        let calls = mock.calls();
        assert_eq!(calls.len(), 1);
        assert!(!calls[0].did_s3, "did_s3 must be false after s3 failure");
        assert!(!calls[0].did_ddb);
    }

    #[tokio::test]
    async fn should_return_ddb_error_when_configured_s3_ran_first() {
        // given
        let mock = MockWriter::new().fail_ddb("01JSCF3W3RCXMSRKNPMQR4T5VF");
        let e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc1", b"payload");

        // when
        let err = mock.process_entry(&e).await.expect_err("ddb fails");

        // then
        assert!(matches!(err, WriteError::Ddb { .. }), "unexpected: {err:?}");
        let calls = mock.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].did_s3,
            "s3 must run first even if ddb is set to fail"
        );
        assert!(!calls[0].did_ddb);
    }
}
