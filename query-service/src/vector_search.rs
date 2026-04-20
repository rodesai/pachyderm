//! Vector-DB search client — thin `reqwest`-based wrapper around
//! `opendata-vector`'s `POST /api/v1/vector/search` endpoint.
//!
//! M3-2 scope: the query-side counterpart to [`consumer::vector_client`] (see
//! `consumer/src/vector_client.rs`). The Consumer owns the UPSERT side;
//! Query Service owns the SEARCH side. The two trait seams deliberately
//! live in their own crates rather than a shared crate — neither callsite
//! consumes the other's verb, and pushing them into `recall-common` would
//! drag reqwest into every dependent (see `state/decisions.md`
//! 2026-04-20 "thin HTTP client" decision).
//!
//! ## Wire contract
//!
//! Confirmed from upstream source at
//! `opendata/vector/src/server/{handlers,request,proto,response}.rs`
//! (branch `main`, commit `de7dbd9`):
//!
//! ```text
//! POST /api/v1/vector/search
//! Content-Type: application/protobuf+json
//! {
//!   "vector": [f32, f32, ...],
//!   "k": u32,
//!   "filter": {
//!     "and": [
//!       { "eq": { "field": "repo", "value": "<slug>" } },
//!       { "in": { "field": "source_type", "values": ["session_summary", ...] } }
//!     ]
//!   }
//! }
//!
//! → 200 {
//!   "status": "success",
//!   "results": [
//!     {
//!       "score": 0.95,
//!       "vector": {
//!         "id": "<doc_id>:<chunk_idx>[:<sha>]",
//!         "attributes": {
//!           "source_type": "session_summary",
//!           "document_id": "...",
//!           "commit_sha": "...",
//!           "vector": [...]     // upstream always echoes the embedding itself
//!         }
//!       }
//!     }
//!   ]
//! }
//! ```
//!
//! `camelCase` convention for request keys (`JsonSearchRequest` uses
//! `#[serde(rename_all = "camelCase")]`). Attribute VALUES are scalar JSON
//! (string/number/bool/array) because `AttributeValueMessage`'s custom
//! `Serialize` flattens the wrapper — see
//! `opendata/vector/src/server/proto.rs` lines 58–72.
//!
//! Content-type is `application/protobuf+json` per upstream's `ProtoJSON`
//! convention (see `response.rs::is_binary_protobuf`). Plain
//! `application/json` falls through to the binary-protobuf branch and fails.

#![allow(clippy::module_name_repetitions)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use thiserror::Error;

/// Filter passed to [`VectorSearchClient::search`]. Shaped to match
/// `PLAN.md` §3.6 (repo scope + source-type allow-list), translated by
/// [`HttpVectorSearchClient`] into upstream's
/// `{ "and": [ { "eq": ... }, { "in": ... } ] }` wire shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchFilter {
    /// `owner/name` repo slug — always an equality filter.
    pub repo: String,
    /// Allow-list of `source_type` values. In M3-2 this is always
    /// `["session_summary", "session_prompt", "issue"]` (log chunks are
    /// excluded by construction — they are index-only, not retrieval-eligible
    /// per PLAN §3.6).
    pub source_types: Vec<String>,
}

/// One search hit returned by the vector DB. `attributes` is a
/// `serde_json::Value` — the Query Service's handler knows which fields it
/// cares about (`document_id`, `source_type`, `started_at`, etc.) and this
/// trait stays opaque to that schema so it doesn't need to change when new
/// attributes get added at ingest time.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    /// Upstream-assigned vector id, of the form `{doc_id}:{chunk_idx}[:{sha}]`.
    pub id: String,
    /// Cosine similarity; higher is better. Upstream `opendata-vector` always
    /// returns this in `[0, 1]` for the HNSW + cosine config M2-3 wires.
    pub score: f32,
    /// Opaque attributes map. Handler decodes the fields it needs.
    pub attributes: Value,
}

/// Errors surfaced by a [`VectorSearchClient`] impl.
#[derive(Debug, Error)]
pub enum SearchError {
    /// Transport / request construction failure (DNS, TCP, TLS, timeout).
    #[error("vector search request failed: {0}")]
    Request(#[from] anyhow::Error),
    /// Non-2xx HTTP response or an unparseable body.
    #[error("vector search response error: {0}")]
    Response(String),
}

/// Client seam between the Query Service and `opendata-vector`'s search HTTP API.
#[async_trait]
pub trait VectorSearchClient: Send + Sync {
    /// Search the vector DB. `filter` is always applied — the caller is
    /// responsible for scoping to a repo + source-type allow-list per
    /// PLAN §3.6. `k` is passed through verbatim; the handler is responsible
    /// for the `* 3` over-fetch.
    async fn search(
        &self,
        embedding: &[f32],
        k: usize,
        filter: SearchFilter,
    ) -> Result<Vec<SearchHit>, SearchError>;
}

/// Default request timeout — generous enough for HNSW cold-miss on a busy
/// local `SlateDB` but short enough to fail loud if the server is wedged.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Real HTTP client. `endpoint` is the base URL (scheme + host + port, no
/// trailing slash); the search path is appended on each call.
pub struct HttpVectorSearchClient {
    endpoint: String,
    http: reqwest::Client,
}

impl std::fmt::Debug for HttpVectorSearchClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpVectorSearchClient")
            .field("endpoint", &self.endpoint)
            .field("http", &"<reqwest::Client>")
            .finish()
    }
}

impl HttpVectorSearchClient {
    /// Construct from a pre-built `reqwest::Client` and base endpoint.
    /// Exposed for composition / tests that spin up a mock HTTP server.
    pub fn new(endpoint: impl Into<String>, http: reqwest::Client) -> Self {
        Self {
            endpoint: trim_trailing_slash(endpoint.into()),
            http,
        }
    }

    /// Read the vector-DB endpoint from `RECALL_VECTOR_ENDPOINT` and build a
    /// default reqwest client. Mirrors Consumer's `HttpVectorClient::from_env`
    /// so a single env var points both halves at the same upstream instance.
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

    fn search_url(&self) -> String {
        format!("{}/api/v1/vector/search", self.endpoint)
    }
}

/// JSON shape mirrors upstream `JsonSearchRequest` (see
/// `vector/src/server/request.rs` lines 216–227):
/// `{ "vector": [...], "k": N, "filter": {...} }`. `k` is `u32` upstream —
/// we serialize as JSON number.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SearchRequestWire {
    vector: Vec<f32>,
    k: u32,
    filter: Value,
}

/// Shape of the upstream response body. We deserialize only the fields we
/// use; extra keys (e.g. `status`) are ignored via serde's default behavior.
#[derive(Debug, Deserialize)]
struct SearchResponseWire {
    #[serde(default)]
    results: Vec<SearchResultWire>,
}

#[derive(Debug, Deserialize)]
struct SearchResultWire {
    score: f32,
    vector: Option<VectorWire>,
}

#[derive(Debug, Deserialize)]
struct VectorWire {
    id: String,
    #[serde(default)]
    attributes: Value,
}

fn build_filter_json(filter: &SearchFilter) -> Value {
    // `{ "and": [ { "eq": { "field": "repo", "value": "<slug>" } },
    //             { "in": { "field": "source_type", "values": [...] } } ] }`
    // If there's only a single source_type we could skip the `in`, but
    // opendata-vector accepts single-element `in` filters fine and the
    // uniform shape keeps the handler simpler.
    json!({
        "and": [
            { "eq": { "field": "repo", "value": filter.repo } },
            { "in": { "field": "source_type", "values": filter.source_types } },
        ]
    })
}

#[async_trait]
impl VectorSearchClient for HttpVectorSearchClient {
    async fn search(
        &self,
        embedding: &[f32],
        k: usize,
        filter: SearchFilter,
    ) -> Result<Vec<SearchHit>, SearchError> {
        // Upstream uses `u32` for `k`; PLAN caps `k` at 100 and we over-fetch
        // by 3x → max value 300. Cast is safe under those bounds; we clamp
        // rather than `try_into` to keep the error type narrow.
        let k_u32 = u32::try_from(k).unwrap_or(u32::MAX);

        let body = SearchRequestWire {
            vector: embedding.to_vec(),
            k: k_u32,
            filter: build_filter_json(&filter),
        };
        let url = self.search_url();
        let resp = self
            .http
            .post(&url)
            .header("content-type", "application/protobuf+json")
            .header("accept", "application/protobuf+json")
            .json(&body)
            .send()
            .await
            .map_err(|e| SearchError::Request(anyhow::Error::from(e)))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(SearchError::Response(format!("HTTP {status}: {text}")));
        }

        let wire: SearchResponseWire = resp
            .json()
            .await
            .map_err(|e| SearchError::Response(format!("response decode: {e}")))?;

        Ok(wire
            .results
            .into_iter()
            .filter_map(|r| {
                let v = r.vector?;
                Some(SearchHit {
                    id: v.id,
                    score: r.score,
                    attributes: v.attributes,
                })
            })
            .collect())
    }
}

fn trim_trailing_slash(s: String) -> String {
    if s.ends_with('/') {
        s.trim_end_matches('/').to_string()
    } else {
        s
    }
}

/// Recorded call captured by [`MockVectorSearchClient`] for assertions.
#[derive(Clone, Debug, PartialEq)]
pub struct MockSearchCall {
    pub embedding: Vec<f32>,
    pub k: usize,
    pub filter: SearchFilter,
}

/// In-memory client for tests — records every search it sees, returns
/// configured hits, and supports a configurable failure mode.
#[derive(Clone, Debug, Default)]
pub struct MockVectorSearchClient {
    inner: Arc<Mutex<MockInner>>,
}

#[derive(Debug, Default)]
struct MockInner {
    calls: Vec<MockSearchCall>,
    hits: Vec<SearchHit>,
    fail: Option<String>,
}

impl MockVectorSearchClient {
    pub fn new() -> Self {
        Self::default()
    }

    /// Configure the mock to return `hits` from every subsequent `search`.
    #[must_use]
    pub fn with_hits(self, hits: Vec<SearchHit>) -> Self {
        self.inner.lock().expect("mock lock").hits = hits;
        self
    }

    /// Configure the mock so every subsequent `search` fails with `msg`.
    #[must_use]
    pub fn fail(self, msg: impl Into<String>) -> Self {
        self.inner.lock().expect("mock lock").fail = Some(msg.into());
        self
    }

    /// All calls ever received, in invocation order.
    #[must_use]
    pub fn calls(&self) -> Vec<MockSearchCall> {
        self.inner.lock().expect("mock lock").calls.clone()
    }
}

#[async_trait]
impl VectorSearchClient for MockVectorSearchClient {
    async fn search(
        &self,
        embedding: &[f32],
        k: usize,
        filter: SearchFilter,
    ) -> Result<Vec<SearchHit>, SearchError> {
        let mut inner = self.inner.lock().expect("mock lock");
        inner.calls.push(MockSearchCall {
            embedding: embedding.to_vec(),
            k,
            filter,
        });
        if let Some(msg) = &inner.fail {
            return Err(SearchError::Response(msg.clone()));
        }
        Ok(inner.hits.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn filter_example() -> SearchFilter {
        SearchFilter {
            repo: "rodesai/pachyderm".into(),
            source_types: vec![
                "session_summary".into(),
                "session_prompt".into(),
                "issue".into(),
            ],
        }
    }

    #[tokio::test]
    async fn should_record_calls_on_mock() {
        // given
        let client = MockVectorSearchClient::new();

        // when
        let _ = client.search(&[0.1, 0.2], 30, filter_example()).await;

        // then
        let calls = client.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].k, 30);
        assert_eq!(calls[0].embedding, vec![0.1, 0.2]);
        assert_eq!(calls[0].filter, filter_example());
    }

    #[tokio::test]
    async fn should_return_hits_configured_on_mock() {
        // given
        let hit = SearchHit {
            id: "doc0:0:abc".into(),
            score: 0.91,
            attributes: json!({"source_type": "session_summary"}),
        };
        let client = MockVectorSearchClient::new().with_hits(vec![hit.clone()]);

        // when
        let out = client
            .search(&[0.0], 3, filter_example())
            .await
            .expect("ok");

        // then
        assert_eq!(out, vec![hit]);
    }

    #[tokio::test]
    async fn should_return_error_when_mock_configured_to_fail() {
        // given
        let client = MockVectorSearchClient::new().fail("boom");

        // when
        let err = client
            .search(&[0.0], 1, filter_example())
            .await
            .expect_err("fails");

        // then
        assert!(matches!(err, SearchError::Response(msg) if msg == "boom"));
        // call still recorded
        assert_eq!(client.calls().len(), 1);
    }

    #[test]
    fn should_build_search_url_by_appending_path() {
        // given
        let c = HttpVectorSearchClient::new("http://opendata-vector:7700", reqwest::Client::new());
        // when/then
        assert_eq!(
            c.search_url(),
            "http://opendata-vector:7700/api/v1/vector/search"
        );
    }

    #[test]
    fn should_trim_trailing_slash_from_endpoint() {
        // given
        let c = HttpVectorSearchClient::new("http://vector:7700/", reqwest::Client::new());
        // when/then
        assert_eq!(c.search_url(), "http://vector:7700/api/v1/vector/search");
    }

    #[test]
    fn should_serialize_filter_as_and_eq_in() {
        // given
        let filter = filter_example();

        // when
        let json = build_filter_json(&filter);

        // then
        let and = json.get("and").and_then(Value::as_array).unwrap();
        assert_eq!(and.len(), 2, "must be and[eq, in]");
        assert_eq!(and[0]["eq"]["field"], "repo");
        assert_eq!(and[0]["eq"]["value"], "rodesai/pachyderm");
        assert_eq!(and[1]["in"]["field"], "source_type");
        let values = and[1]["in"]["values"].as_array().unwrap();
        assert_eq!(values.len(), 3);
        assert_eq!(values[0], "session_summary");
    }
}
