//! Vector-DB client — thin `reqwest`-based wrapper around `opendata-vector`'s
//! `POST /api/v1/vector/write` endpoint.
//!
//! M2-3 scope: a single `upsert` call used by [`Writer::process_entry`](crate::writer::Writer::process_entry) to
//! persist one vector per `(document, commit_sha)` pair (`PLAN.md` §3.8 option b).
//! Search / get / delete stay out of scope — the query path is M3.
//!
//! ## Why roll our own
//!
//! Upstream `opendata-vector` exposes its HTTP contract as an `axum` server
//! (see `vector/src/server/{handlers,request,vector}.rs`) but does **not**
//! publish a dedicated Rust client crate. The lib-level `VectorDb` type
//! exists but pulls in `SlateDB` and the full storage stack — far too heavy
//! for the consumer. A small `reqwest`-over-JSON client matches the exact
//! wire contract (`JsonWriteRequest` in upstream's `server/request.rs`)
//! without the transitive weight.
//!
//! Wire format confirmed from upstream source:
//! ```text
//! POST /api/v1/vector/write
//! Content-Type: application/protobuf+json
//! {
//!   "upsertVectors": [
//!     {
//!       "id": "<doc_id>:<chunk_idx>[:<commit_sha>]",
//!       "attributes": {
//!         "vector": [f32, f32, ...],      // REQUIRED; rejected if absent
//!         "source_type": "session_summary"|...,
//!         "document_id": "<document_id>",
//!         "repo": "<owner>/<name>",        // M5-3a: stamped for
//!                                          // query-service's eq(repo) filter
//!         "commit_sha": "<sha>"            // optional; omitted when empty
//!       }
//!     }
//!   ]
//! }
//! ```
//! `camelCase` is the upstream JSON convention (`JsonWriteRequest` uses
//! `#[serde(rename_all = "camelCase")]`). Attribute KEYS are free-form — the
//! server either matches its declared schema or falls through to
//! `infer_json_value`. We emit `snake_case` attribute names to match `PLAN.md`
//! §3.5 (`source_type`, `document_id`, `commit_sha`).
//!
//! ## Trait seam
//!
//! Mirrors the [`EntryWriter`](crate::writer::EntryWriter) pattern: one real
//! impl ([`HttpVectorClient`]) and one test impl ([`MockVectorClient`]).
//! Tests drive the mock; production wires the real client via
//! [`HttpVectorClient::from_env`].

#![allow(clippy::module_name_repetitions)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde::Serialize;
use serde_json::{Map, Value};
use thiserror::Error;

/// One vector to upsert into `opendata-vector`.
///
/// Constructed by [`Writer::process_entry`](crate::writer::Writer::process_entry)
/// from a `(chunk, embedding, commit_sha?)` triple per `PLAN.md` §3.8 option b.
#[derive(Clone, Debug, PartialEq)]
pub struct Vector {
    /// Upstream requires non-empty unique id. M2-3 format per task brief:
    /// `{doc_id}:{chunk_index}[:{commit_sha}]`.
    pub id: String,
    /// Maps to the `source_type` vector-DB attribute (PLAN §3.5).
    /// One of: `session_summary`, `session_prompt`, `session_log_chunk`, `issue`.
    pub source_type: String,
    /// The logical document id (ULID), copied onto every chunk-vector for
    /// commit-to-sessions joins in the Query Service.
    pub document_id: String,
    /// Owner/name repo slug this vector belongs to (M5-3a). Stamped as the
    /// `repo` vector-DB attribute so query-service's semantic search can
    /// apply `eq(repo, <slug>)` (see
    /// `query-service/src/vector_search.rs::build_filter_json`) without
    /// matching cross-repo vectors. Threaded in from
    /// [`SessionMetadata.repo`](recall_schema::SessionMetadata) by
    /// [`fan_out_vectors`](crate::writer::fan_out_vectors).
    pub repo: String,
    /// Commit SHA this vector represents, if the session had any. `None`
    /// means the session had an empty `commit_shas` list; the id then
    /// drops the trailing segment.
    pub commit_sha: Option<String>,
    /// The embedding itself. Length must match the server's configured
    /// `dimensions`; we do NOT validate dimension here — upstream rejects
    /// mismatches with a 400.
    pub embedding: Vec<f32>,
}

/// Errors surfaced by a [`VectorClient`] impl.
#[derive(Debug, Error)]
pub enum VectorError {
    /// Non-2xx HTTP response or a transport failure.
    #[error("vector upsert failed (endpoint={endpoint}, count={count}): {source}")]
    Upsert {
        endpoint: String,
        count: usize,
        #[source]
        source: anyhow::Error,
    },
}

/// Client seam between the consumer writer and `opendata-vector`'s HTTP API.
#[async_trait]
pub trait VectorClient: Send + Sync {
    /// Upsert a batch of vectors. Empty input is a no-op (caller contract:
    /// the writer already skips the call when the document has zero chunks).
    async fn upsert(&self, vectors: &[Vector]) -> Result<(), VectorError>;
}

/// Default request timeout — generous enough for a busy local `SlateDB`
/// instance on a CI box but short enough to fail loud if the server is wedged.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Real HTTP client. `endpoint` is the base URL (scheme + host + port, no
/// trailing slash); the upsert path is appended on each call.
pub struct HttpVectorClient {
    endpoint: String,
    http: reqwest::Client,
}

impl std::fmt::Debug for HttpVectorClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpVectorClient")
            .field("endpoint", &self.endpoint)
            .field("http", &"<reqwest::Client>")
            .finish()
    }
}

impl HttpVectorClient {
    /// Construct from a pre-built `reqwest::Client` and base endpoint.
    /// Exposed for composition / tests that spin up a mock HTTP server.
    pub fn new(endpoint: impl Into<String>, http: reqwest::Client) -> Self {
        Self {
            endpoint: trim_trailing_slash(endpoint.into()),
            http,
        }
    }

    /// Read the vector-DB endpoint from `RECALL_VECTOR_ENDPOINT` and build a
    /// default reqwest client with a sensible timeout.
    ///
    /// # Errors
    /// Errors if `RECALL_VECTOR_ENDPOINT` is unset / empty or if building the
    /// HTTP client fails (unlikely; rustls-only defaults).
    pub fn from_env() -> anyhow::Result<Self> {
        let endpoint = std::env::var("RECALL_VECTOR_ENDPOINT").map_err(|_| {
            anyhow::anyhow!("RECALL_VECTOR_ENDPOINT must be set (e.g. http://opendata-vector:7700)")
        })?;
        if endpoint.trim().is_empty() {
            anyhow::bail!("RECALL_VECTOR_ENDPOINT must be a non-empty URL");
        }
        let http = reqwest::Client::builder()
            .timeout(DEFAULT_TIMEOUT)
            .build()
            .map_err(|e| anyhow::anyhow!("reqwest client build failed: {e}"))?;
        Ok(Self::new(endpoint, http))
    }

    fn write_url(&self) -> String {
        format!("{}/api/v1/vector/write", self.endpoint)
    }
}

/// JSON shape mirrors upstream `JsonWriteRequest` (see `vector/src/server/request.rs`):
/// `{ "upsertVectors": [ { "id": "...", "attributes": { ... } } ] }`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct WriteRequestWire {
    upsert_vectors: Vec<VectorWire>,
}

#[derive(Debug, Serialize)]
struct VectorWire {
    id: String,
    // Map rather than named struct because upstream's parser accepts an
    // arbitrary attribute map and keys are schema-driven.
    attributes: Map<String, Value>,
}

fn vector_to_wire(v: &Vector) -> VectorWire {
    let mut attrs = Map::new();
    // `vector` is the required magic field (upstream's VECTOR_FIELD_NAME).
    attrs.insert(
        "vector".to_string(),
        Value::Array(
            v.embedding
                .iter()
                .map(|x| {
                    Value::Number(
                        serde_json::Number::from_f64(f64::from(*x))
                            // NaN/Inf cannot survive JSON; upstream's parser
                            // would reject the request anyway. We substitute
                            // 0.0 so the failure mode is a clean server-side
                            // reject instead of a panic here.
                            .unwrap_or_else(|| serde_json::Number::from(0)),
                    )
                })
                .collect(),
        ),
    );
    attrs.insert(
        "source_type".to_string(),
        Value::String(v.source_type.clone()),
    );
    attrs.insert(
        "document_id".to_string(),
        Value::String(v.document_id.clone()),
    );
    // M5-3a: stamp `repo` so query-service's semantic search filter
    // (`eq(repo, <slug>)` in vector_search.rs::build_filter_json) matches.
    // Without this attribute, every semantic query returned zero hits
    // because the filter rejected every vector in the index.
    attrs.insert("repo".to_string(), Value::String(v.repo.clone()));
    if let Some(sha) = &v.commit_sha {
        attrs.insert("commit_sha".to_string(), Value::String(sha.clone()));
    }
    VectorWire {
        id: v.id.clone(),
        attributes: attrs,
    }
}

#[async_trait]
impl VectorClient for HttpVectorClient {
    async fn upsert(&self, vectors: &[Vector]) -> Result<(), VectorError> {
        if vectors.is_empty() {
            return Ok(());
        }
        let body = WriteRequestWire {
            upsert_vectors: vectors.iter().map(vector_to_wire).collect(),
        };
        let url = self.write_url();
        // Use `application/protobuf+json` per upstream's ProtoJSON convention
        // (see `vector/src/server/response.rs::is_binary_protobuf`). Plain
        // `application/json` is NOT in upstream's check list — it would be
        // treated as binary protobuf (the default branch) and fail to decode.
        let resp = self
            .http
            .post(&url)
            .header("content-type", "application/protobuf+json")
            .header("accept", "application/protobuf+json")
            .json(&body)
            .send()
            .await
            .map_err(|e| VectorError::Upsert {
                endpoint: url.clone(),
                count: vectors.len(),
                source: anyhow::Error::from(e),
            })?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(VectorError::Upsert {
                endpoint: url,
                count: vectors.len(),
                source: anyhow::anyhow!("HTTP {status}: {text}"),
            });
        }
        Ok(())
    }
}

fn trim_trailing_slash(s: String) -> String {
    if s.ends_with('/') {
        s.trim_end_matches('/').to_string()
    } else {
        s
    }
}

/// In-memory client for tests — records every upsert batch it sees and
/// supports a configurable failure mode.
#[derive(Clone, Debug, Default)]
pub struct MockVectorClient {
    inner: Arc<Mutex<MockInner>>,
}

#[derive(Debug, Default)]
struct MockInner {
    /// Every batch of vectors that was passed to `upsert`, in call order.
    calls: Vec<Vec<Vector>>,
    /// When `Some`, the next (and every subsequent) `upsert` returns an error.
    fail: Option<String>,
}

impl MockVectorClient {
    pub fn new() -> Self {
        Self::default()
    }

    /// Configure the mock so every subsequent `upsert` call fails with the
    /// given message.
    #[must_use]
    pub fn fail(self, msg: impl Into<String>) -> Self {
        self.inner.lock().expect("mock lock").fail = Some(msg.into());
        self
    }

    /// All batches ever passed to `upsert`, in invocation order.
    #[must_use]
    pub fn calls(&self) -> Vec<Vec<Vector>> {
        self.inner.lock().expect("mock lock").calls.clone()
    }

    /// Flat list of every upserted vector, in call+position order.
    #[must_use]
    pub fn all_vectors(&self) -> Vec<Vector> {
        self.inner
            .lock()
            .expect("mock lock")
            .calls
            .iter()
            .flat_map(|b| b.iter().cloned())
            .collect()
    }
}

#[async_trait]
impl VectorClient for MockVectorClient {
    async fn upsert(&self, vectors: &[Vector]) -> Result<(), VectorError> {
        let mut inner = self.inner.lock().expect("mock lock");
        inner.calls.push(vectors.to_vec());
        if let Some(msg) = &inner.fail {
            return Err(VectorError::Upsert {
                endpoint: "mock".to_string(),
                count: vectors.len(),
                source: anyhow::anyhow!("{msg}"),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(id: &str, sha: Option<&str>) -> Vector {
        Vector {
            id: id.into(),
            source_type: "session_summary".into(),
            document_id: "doc0".into(),
            repo: "owner/repo".into(),
            commit_sha: sha.map(std::string::ToString::to_string),
            embedding: vec![0.1, 0.2, 0.3],
        }
    }

    #[tokio::test]
    async fn should_record_upsert_calls_on_mock() {
        // given
        let client = MockVectorClient::new();
        let batch = vec![v("doc0:0:abc", Some("abc")), v("doc0:0:def", Some("def"))];

        // when
        client.upsert(&batch).await.expect("ok");

        // then
        assert_eq!(client.calls().len(), 1);
        assert_eq!(client.calls()[0], batch);
        assert_eq!(client.all_vectors().len(), 2);
    }

    #[tokio::test]
    async fn should_return_error_when_mock_configured_to_fail() {
        // given
        let client = MockVectorClient::new().fail("boom");

        // when
        let err = client
            .upsert(&[v("doc0:0", None)])
            .await
            .expect_err("fails");

        // then
        assert!(matches!(err, VectorError::Upsert { .. }));
        // Call still recorded so tests can assert the write was attempted.
        assert_eq!(client.calls().len(), 1);
    }

    #[tokio::test]
    async fn should_noop_on_empty_upsert_against_http_client() {
        // given — an HttpVectorClient pointed at a deliberately-bad URL.
        // Empty upsert must short-circuit without dialing anything.
        let client = HttpVectorClient::new(
            "http://127.0.0.1:1",
            reqwest::Client::builder()
                .timeout(Duration::from_millis(100))
                .build()
                .unwrap(),
        );

        // when/then
        client.upsert(&[]).await.expect("empty batch must noop");
    }

    #[test]
    fn should_build_write_url_by_appending_path() {
        // given
        let c = HttpVectorClient::new("http://opendata-vector:7700", reqwest::Client::new());
        // when/then
        assert_eq!(
            c.write_url(),
            "http://opendata-vector:7700/api/v1/vector/write"
        );
    }

    #[test]
    fn should_trim_trailing_slash_from_endpoint() {
        // given
        let c = HttpVectorClient::new("http://vector:7700/", reqwest::Client::new());
        // when/then
        assert_eq!(c.write_url(), "http://vector:7700/api/v1/vector/write");
    }

    #[test]
    fn should_serialize_vector_to_wire_with_required_attributes() {
        // given
        let vec = Vector {
            id: "doc0:1:abc".into(),
            source_type: "session_log_chunk".into(),
            document_id: "doc0".into(),
            repo: "rodesai/pachyderm".into(),
            commit_sha: Some("abc1234".into()),
            embedding: vec![0.5, -0.5],
        };

        // when
        let wire = vector_to_wire(&vec);
        let json = serde_json::to_value(&wire).unwrap();

        // then
        assert_eq!(json["id"], "doc0:1:abc");
        let attrs = json["attributes"].as_object().unwrap();
        assert!(
            attrs.contains_key("vector"),
            "upstream rejects without `vector` attribute"
        );
        assert_eq!(attrs["source_type"], "session_log_chunk");
        assert_eq!(attrs["document_id"], "doc0");
        // M5-3a: repo attribute must be present so query-service's
        // eq(repo, <slug>) filter matches this vector.
        assert_eq!(attrs["repo"], "rodesai/pachyderm");
        assert_eq!(attrs["commit_sha"], "abc1234");
    }

    #[test]
    fn should_omit_commit_sha_attribute_when_none() {
        // given
        let vec = Vector {
            id: "doc0:0".into(),
            source_type: "session_summary".into(),
            document_id: "doc0".into(),
            repo: "rodesai/pachyderm".into(),
            commit_sha: None,
            embedding: vec![0.1],
        };

        // when
        let wire = vector_to_wire(&vec);
        let json = serde_json::to_value(&wire).unwrap();

        // then
        let attrs = json["attributes"].as_object().unwrap();
        assert!(
            !attrs.contains_key("commit_sha"),
            "commit_sha must be absent when None"
        );
        // M5-3a: repo must still be present even when commit_sha is None —
        // the filter does not depend on commit presence.
        assert_eq!(attrs["repo"], "rodesai/pachyderm");
    }

    #[test]
    fn should_wrap_upsert_vectors_under_camel_case_key() {
        // given — upstream JsonWriteRequest uses #[serde(rename_all = "camelCase")]
        // so the top-level key must be `upsertVectors`, not `upsert_vectors`.
        let req = WriteRequestWire {
            upsert_vectors: vec![vector_to_wire(&v("id0", None))],
        };

        // when
        let json = serde_json::to_value(&req).unwrap();

        // then
        assert!(
            json.get("upsertVectors").is_some(),
            "must serialize as camelCase upsertVectors"
        );
        assert!(
            json.get("upsert_vectors").is_none(),
            "snake_case would not be accepted by upstream parser"
        );
    }

    #[tokio::test]
    async fn should_surface_http_error_as_upsert_error() {
        // given — point at an unroutable address with a tiny timeout; the
        // connect will fail before anything answers.
        let client = HttpVectorClient::new(
            "http://127.0.0.1:1",
            reqwest::Client::builder()
                .timeout(Duration::from_millis(50))
                .build()
                .unwrap(),
        );

        // when
        let err = client
            .upsert(&[v("id0", None)])
            .await
            .expect_err("connection must fail");

        // then
        assert!(matches!(err, VectorError::Upsert { count: 1, .. }));
    }
}
