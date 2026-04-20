use std::sync::Arc;

use axum_test::TestServer;
use query_service::types::ContextResult;
use query_service::{
    router_with_state, AppState, AuthState, DdbSessionsClient, HttpVectorSearchClient, IssueDetail,
    MockDdbSessionsClient, MockS3ExcerptClient, MockS3RawClient, MockVectorSearchClient,
    S3ExcerptClient, S3RawClient, SearchHit, SessionDetail, SessionMatch, VectorSearchClient,
};
use recall_embed::{Embedder, MockEmbedder};
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Build a test server with a mock embedder + mock vector client + mock
/// DDB client + mock S3 excerpt client. Tests that want to inspect / seed
/// results pass their own clients in via the fuller builders below.
fn server_with(vector_client: Arc<dyn VectorSearchClient>) -> TestServer {
    server_with_clients(vector_client, Arc::new(MockDdbSessionsClient::new()))
}

fn server_with_clients(
    vector_client: Arc<dyn VectorSearchClient>,
    ddb_client: Arc<dyn DdbSessionsClient>,
) -> TestServer {
    server_with_all(
        vector_client,
        ddb_client,
        Arc::new(MockS3ExcerptClient::new()),
        Arc::new(MockS3RawClient::new()),
    )
}

fn server_with_all(
    vector_client: Arc<dyn VectorSearchClient>,
    ddb_client: Arc<dyn DdbSessionsClient>,
    s3_client: Arc<dyn S3ExcerptClient>,
    s3_raw_client: Arc<dyn S3RawClient>,
) -> TestServer {
    let state = AppState::new(
        AuthState::new("test-secret"),
        Arc::new(MockEmbedder::default_1024()) as Arc<dyn Embedder>,
        vector_client,
        ddb_client,
        s3_client,
        s3_raw_client,
    );
    TestServer::new(router_with_state(state)).expect("build TestServer")
}

fn server() -> TestServer {
    server_with(Arc::new(MockVectorSearchClient::new()))
}

// ---------------- M3-1 baseline tests (migrated to AppState) ----------------

#[tokio::test]
async fn should_return_200_on_healthz_without_auth() {
    // given
    let server = server();

    // when
    let response = server.get("/healthz").await;

    // then
    response.assert_status_ok();
    response.assert_text("ok");
}

#[tokio::test]
async fn should_return_401_on_context_without_auth() {
    // given
    let server = server();

    // when
    let response = server
        .post("/v1/context")
        .json(&json!({ "prompt": "x", "repo": "a/b" }))
        .await;

    // then
    response.assert_status_unauthorized();
    response.assert_json(&json!({ "error": "unauthorized" }));
}

#[tokio::test]
async fn should_return_401_on_wrong_secret() {
    // given
    let server = server();

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer not-the-secret")
        .json(&json!({ "prompt": "x", "repo": "a/b" }))
        .await;

    // then
    response.assert_status_unauthorized();
    response.assert_json(&json!({ "error": "unauthorized" }));
}

#[tokio::test]
async fn should_return_200_with_empty_results_on_valid_request_with_auth() {
    // given — no hits seeded on the mock
    let server = server();

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "how do we chunk sessions?",
            "repo": "rodesai/pachyderm",
            "k": 10
        }))
        .await;

    // then
    response.assert_status_ok();
    response.assert_json(&json!({ "results": [] }));
}

#[tokio::test]
async fn should_return_400_on_empty_prompt() {
    // given
    let server = server();

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({ "prompt": "", "repo": "a/b" }))
        .await;

    // then
    response.assert_status_bad_request();
    let body: serde_json::Value = response.json();
    assert_eq!(body["error"], "invalid_request");
    assert!(
        body["reason"]
            .as_str()
            .unwrap_or_default()
            .contains("prompt"),
        "reason should mention prompt, got: {body}"
    );
}

#[tokio::test]
async fn should_return_400_on_empty_repo() {
    // given
    let server = server();

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({ "prompt": "x", "repo": "" }))
        .await;

    // then
    response.assert_status_bad_request();
    let body: serde_json::Value = response.json();
    assert_eq!(body["error"], "invalid_request");
    assert!(
        body["reason"].as_str().unwrap_or_default().contains("repo"),
        "reason should mention repo, got: {body}"
    );
}

#[tokio::test]
async fn should_return_400_on_k_zero() {
    // given
    let server = server();

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({ "prompt": "x", "repo": "a/b", "k": 0 }))
        .await;

    // then
    response.assert_status_bad_request();
    let body: serde_json::Value = response.json();
    assert_eq!(body["error"], "invalid_request");
    assert!(
        body["reason"].as_str().unwrap_or_default().contains('k'),
        "reason should mention k, got: {body}"
    );
}

#[tokio::test]
async fn should_return_400_on_k_over_100() {
    // given
    let server = server();

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({ "prompt": "x", "repo": "a/b", "k": 101 }))
        .await;

    // then
    response.assert_status_bad_request();
    let body: serde_json::Value = response.json();
    assert_eq!(body["error"], "invalid_request");
    assert!(
        body["reason"].as_str().unwrap_or_default().contains('k'),
        "reason should mention k, got: {body}"
    );
}

#[tokio::test]
async fn should_accept_omitted_commit_shas_and_include_issues() {
    // given
    let server = server();

    // when: no `commit_shas` and no `include_issues` — serde defaults must kick in
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "a/b"
        }))
        .await;

    // then
    response.assert_status_ok();
    response.assert_json(&json!({ "results": [] }));
}

#[tokio::test]
async fn should_respect_snake_case_source_type_on_response() {
    // given: a ContextResult whose source_type mirrors recall_common::ChunkSource
    let result = ContextResult {
        source_type: "session_summary".into(),
        source_id: "01JS8R4RCHW4TKN5QMPR6BV1AX".into(),
        score: 0.83,
        reason: "vector".into(),
        commits: vec!["abc1234".into()],
        summary_excerpt: "...".into(),
        s3_url: "s3://bucket/key".into(),
        started_at: "2026-04-19T16:30:00Z".into(),
    };

    // when: round-trip through JSON
    let encoded = serde_json::to_value(&result).expect("serialize ContextResult");
    let decoded: ContextResult =
        serde_json::from_value(encoded.clone()).expect("deserialize ContextResult");

    // then
    assert_eq!(encoded["source_type"], "session_summary");
    assert_eq!(decoded.source_type, "session_summary");
}

// ---------------- M3-2 semantic-branch tests ----------------

fn seeded_hit(doc_id: &str, source_type: &str, score: f32) -> SearchHit {
    SearchHit {
        id: format!("{doc_id}:0"),
        score,
        attributes: json!({
            "source_type": source_type,
            "document_id": doc_id,
            "commit_sha": "abc1234",
            "started_at": "2026-04-19T00:00:00Z",
        }),
    }
}

#[tokio::test]
async fn should_return_empty_results_when_vector_search_returns_no_hits() {
    // given — mock client with no hits seeded
    let mock = Arc::new(MockVectorSearchClient::new());
    let server = server_with(mock);

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "nothing to see",
            "repo": "rodesai/pachyderm",
            "k": 5
        }))
        .await;

    // then
    response.assert_status_ok();
    response.assert_json(&json!({ "results": [] }));
}

#[tokio::test]
async fn should_return_semantic_hits_with_reason_vector_on_valid_request() {
    // given — three seeded hits of assorted source types
    let hits = vec![
        seeded_hit("doc0", "session_summary", 0.91),
        seeded_hit("doc1", "session_prompt", 0.83),
        seeded_hit("doc2", "issue", 0.71),
    ];
    let mock = Arc::new(MockVectorSearchClient::new().with_hits(hits));
    let server = server_with(mock);

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "how do we chunk logs?",
            "repo": "rodesai/pachyderm",
            "k": 3
        }))
        .await;

    // then
    response.assert_status_ok();
    let body: Value = response.json();
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 3);
    for r in results {
        assert_eq!(r["reason"], "vector");
    }
    assert_eq!(results[0]["source_type"], "session_summary");
    assert_eq!(results[0]["source_id"], "doc0");
    assert!((results[0]["score"].as_f64().unwrap() - 0.91).abs() < 1e-4);
    assert_eq!(results[0]["commits"][0], "abc1234");
}

#[tokio::test]
async fn should_overfetch_k_times_3_from_vector_backend() {
    // given
    let mock = Arc::new(MockVectorSearchClient::new());
    let server = server_with(mock.clone());

    // when
    server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "how do we embed?",
            "repo": "rodesai/pachyderm",
            "k": 7
        }))
        .await;

    // then
    let calls = mock.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].k, 21, "k=7 must over-fetch 21 (k*3)");
}

#[tokio::test]
async fn should_apply_repo_filter_to_vector_search() {
    // given
    let mock = Arc::new(MockVectorSearchClient::new());
    let server = server_with(mock.clone());

    // when
    server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "acme/widgets",
            "k": 4
        }))
        .await;

    // then
    let calls = mock.calls();
    assert_eq!(calls[0].filter.repo, "acme/widgets");
}

#[tokio::test]
async fn should_filter_to_session_summary_prompt_and_issue_source_types() {
    // given
    let mock = Arc::new(MockVectorSearchClient::new());
    let server = server_with(mock.clone());

    // when
    server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "k": 4
        }))
        .await;

    // then — exactly the three PLAN §3.6 source types, no session_log_chunk.
    let calls = mock.calls();
    let types = &calls[0].filter.source_types;
    assert_eq!(types.len(), 3);
    assert!(types.iter().any(|t| t == "session_summary"));
    assert!(types.iter().any(|t| t == "session_prompt"));
    assert!(types.iter().any(|t| t == "issue"));
    assert!(
        !types.iter().any(|t| t == "session_log_chunk"),
        "log chunks must be excluded by the semantic filter"
    );
}

#[tokio::test]
async fn should_exclude_session_log_chunk_from_semantic_results() {
    // given — the source-type allow-list sent to the backend drives this.
    // By construction the backend will never see session_log_chunk in the
    // filter. We verify that via the mock's recorded filter.
    let mock = Arc::new(MockVectorSearchClient::new());
    let server = server_with(mock.clone());

    // when
    server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "what did the logs say",
            "repo": "rodesai/pachyderm",
            "k": 10
        }))
        .await;

    // then
    let calls = mock.calls();
    assert!(
        !calls[0]
            .filter
            .source_types
            .iter()
            .any(|t| t == "session_log_chunk"),
        "filter must exclude session_log_chunk"
    );
}

/// Fake embedder that always errors — exercises the 500 path without
/// requiring a real upstream HTTP call.
struct ExplodingEmbedder;

#[async_trait::async_trait]
impl Embedder for ExplodingEmbedder {
    fn dimension(&self) -> usize {
        1024
    }
    async fn embed_batch(
        &self,
        _chunks: &[recall_common::Chunk],
    ) -> Result<Vec<(recall_common::Chunk, Vec<f32>)>, recall_embed::EmbedError> {
        Err(recall_embed::EmbedError::Request(anyhow::anyhow!(
            "simulated embedder outage"
        )))
    }
}

#[tokio::test]
async fn should_return_500_when_embedder_fails() {
    // given
    let state = AppState::new(
        AuthState::new("test-secret"),
        Arc::new(ExplodingEmbedder) as Arc<dyn Embedder>,
        Arc::new(MockVectorSearchClient::new()),
        Arc::new(MockDdbSessionsClient::new()),
        Arc::new(MockS3ExcerptClient::new()),
        Arc::new(MockS3RawClient::new()),
    );
    let server = TestServer::new(router_with_state(state)).expect("build TestServer");

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "k": 5
        }))
        .await;

    // then
    response.assert_status(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    let body: Value = response.json();
    assert_eq!(body["error"], "internal_error");
}

#[tokio::test]
async fn should_return_500_when_vector_search_fails() {
    // given
    let mock = Arc::new(MockVectorSearchClient::new().fail("backend unreachable"));
    let server = server_with(mock);

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "k": 5
        }))
        .await;

    // then
    response.assert_status(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    let body: Value = response.json();
    assert_eq!(body["error"], "internal_error");
}

// ---------------- HTTP-level integration: wiremock-backed search ----------------
//
// These tests exercise HttpVectorSearchClient directly against a wiremock
// mock of upstream opendata-vector. They lock in: (a) the POST path, (b)
// the JSON body shape (vector / k / filter), (c) response parsing. The
// MockVectorSearchClient tests above exercise the handler wiring; these
// exercise the wire contract.

#[tokio::test]
async fn should_issue_post_to_vector_search_path() {
    // given — a wiremock server matching POST /api/v1/vector/search
    let mock_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/vector/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "success",
            "results": []
        })))
        .expect(1)
        .mount(&mock_server)
        .await;

    let client = HttpVectorSearchClient::new(mock_server.uri(), reqwest::Client::new());

    // when
    let out = client
        .search(
            &[0.1, 0.2, 0.3],
            9,
            query_service::SearchFilter {
                repo: "rodesai/pachyderm".into(),
                source_types: vec!["session_summary".into()],
            },
        )
        .await
        .expect("ok");

    // then
    assert!(out.is_empty());
    // wiremock's `.expect(1)` asserts the call count on drop.
}

#[tokio::test]
async fn should_parse_search_hits_from_upstream_response() {
    // given — upstream's success shape per vector/src/server/proto.rs
    let mock_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/vector/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "success",
            "results": [
                {
                    "score": 0.95,
                    "vector": {
                        "id": "doc0:0:abc",
                        "attributes": {
                            "source_type": "session_summary",
                            "document_id": "doc0",
                            "commit_sha": "abc1234",
                            "started_at": "2026-04-19T00:00:00Z"
                        }
                    }
                }
            ]
        })))
        .mount(&mock_server)
        .await;

    let client = HttpVectorSearchClient::new(mock_server.uri(), reqwest::Client::new());

    // when
    let out = client
        .search(
            &[0.1],
            3,
            query_service::SearchFilter {
                repo: "r".into(),
                source_types: vec!["session_summary".into()],
            },
        )
        .await
        .expect("ok");

    // then
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].id, "doc0:0:abc");
    assert!((out[0].score - 0.95).abs() < 1e-4);
    assert_eq!(out[0].attributes["document_id"], "doc0");
}

#[tokio::test]
async fn should_return_response_error_on_non_2xx_from_upstream() {
    // given
    let mock_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/vector/search"))
        .respond_with(
            ResponseTemplate::new(500).set_body_string(r#"{"status":"error","message":"boom"}"#),
        )
        .mount(&mock_server)
        .await;

    let client = HttpVectorSearchClient::new(mock_server.uri(), reqwest::Client::new());

    // when
    let err = client
        .search(
            &[0.1],
            1,
            query_service::SearchFilter {
                repo: "r".into(),
                source_types: vec!["session_summary".into()],
            },
        )
        .await
        .expect_err("500 must surface");

    // then
    assert!(matches!(
        err,
        query_service::SearchError::Response(msg) if msg.contains("500")
    ));
}

// ---------------- M3-3 commit-branch tests ----------------

fn session_match(session_id: &str, commits: &[&str]) -> SessionMatch {
    SessionMatch {
        session_id: session_id.into(),
        repo: "rodesai/pachyderm".into(),
        matched_commits: commits.iter().map(|c| (*c).to_string()).collect(),
        started_at: "2026-04-19T00:00:00Z".into(),
        s3_prefix: Some(format!("session/rodesai/pachyderm/{session_id}/")),
        tags: vec!["worker-1".into()],
    }
}

#[tokio::test]
async fn should_return_empty_commit_results_when_commit_shas_empty() {
    // given — empty commit_shas in request must skip the DDB branch.
    let ddb = Arc::new(MockDdbSessionsClient::new());
    let server = server_with_clients(Arc::new(MockVectorSearchClient::new()), ddb.clone());

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "k": 5
        }))
        .await;

    // then
    response.assert_status_ok();
    response.assert_json(&json!({ "results": [] }));
    assert!(
        ddb.calls().is_empty(),
        "empty commit_shas must short-circuit DDB"
    );
}

#[tokio::test]
async fn should_return_commit_hits_from_ddb_gsi_when_commits_provided() {
    // given — MockDdbSessionsClient seeded with 2 sessions matching 2
    // requested commits.
    let ddb = Arc::new(MockDdbSessionsClient::new().with_sessions(vec![
        session_match("01JS_A", &["sha-aaa"]),
        session_match("01JS_B", &["sha-bbb"]),
    ]));
    let server = server_with_clients(Arc::new(MockVectorSearchClient::new()), ddb);

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "what changed recently?",
            "repo": "rodesai/pachyderm",
            "commit_shas": ["sha-aaa", "sha-bbb"],
            "k": 10
        }))
        .await;

    // then — two commit hits, each with reason="commit".
    response.assert_status_ok();
    let body: Value = response.json();
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 2);
    for r in results {
        assert_eq!(r["reason"], "commit");
    }
    let ids: Vec<&str> = results
        .iter()
        .map(|r| r["source_id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"01JS_A"));
    assert!(ids.contains(&"01JS_B"));
}

#[tokio::test]
async fn should_score_sessions_by_commit_coverage() {
    // given — one session covering 2 of 3 requested commits → ~0.667.
    let ddb = Arc::new(
        MockDdbSessionsClient::new()
            .with_sessions(vec![session_match("01JS_COV", &["sha-aaa", "sha-bbb"])]),
    );
    let server = server_with_clients(Arc::new(MockVectorSearchClient::new()), ddb);

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "commit_shas": ["sha-aaa", "sha-bbb", "sha-ccc"],
            "k": 10
        }))
        .await;

    // then
    response.assert_status_ok();
    let body: Value = response.json();
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    let score = results[0]["score"].as_f64().unwrap();
    assert!(
        (score - 2.0_f64 / 3.0_f64).abs() < 1e-4,
        "expected 2/3 coverage, got {score}"
    );
}

#[tokio::test]
async fn should_dedupe_sessions_across_commit_hits() {
    // given — one session linked to two of the requested commits should
    // appear ONCE in the results, not twice. Coverage 2/2 = 1.0.
    let ddb = Arc::new(
        MockDdbSessionsClient::new()
            .with_sessions(vec![session_match("01JS_BOTH", &["sha-aaa", "sha-bbb"])]),
    );
    let server = server_with_clients(Arc::new(MockVectorSearchClient::new()), ddb);

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "commit_shas": ["sha-aaa", "sha-bbb"],
            "k": 10
        }))
        .await;

    // then
    response.assert_status_ok();
    let body: Value = response.json();
    let results = body["results"].as_array().unwrap();
    assert_eq!(
        results.len(),
        1,
        "session must appear once despite 2 commit hits"
    );
    assert_eq!(results[0]["source_id"], "01JS_BOTH");
    let score = results[0]["score"].as_f64().unwrap();
    assert!((score - 1.0).abs() < 1e-4);
}

#[tokio::test]
async fn should_filter_commit_hits_by_repo() {
    // given — one session in rodesai/pachyderm, one in acme/widgets, both
    // matching the same commit. Request scopes to rodesai/pachyderm only.
    let other = SessionMatch {
        repo: "acme/widgets".into(),
        ..session_match("01JS_OTHER", &["sha-aaa"])
    };
    let ddb = Arc::new(
        MockDdbSessionsClient::new()
            .with_sessions(vec![session_match("01JS_A", &["sha-aaa"]), other]),
    );
    let server = server_with_clients(Arc::new(MockVectorSearchClient::new()), ddb);

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "commit_shas": ["sha-aaa"],
            "k": 10
        }))
        .await;

    // then — only the in-repo session is returned.
    response.assert_status_ok();
    let body: Value = response.json();
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["source_id"], "01JS_A");
}

#[tokio::test]
async fn should_return_500_when_ddb_query_fails() {
    // given — DDB mock configured to fail.
    let ddb = Arc::new(MockDdbSessionsClient::new().fail("simulated DDB outage"));
    let server = server_with_clients(Arc::new(MockVectorSearchClient::new()), ddb);

    // when — commit_shas must be non-empty so the branch actually runs.
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "commit_shas": ["sha-aaa"],
            "k": 5
        }))
        .await;

    // then
    response.assert_status(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    let body: Value = response.json();
    assert_eq!(body["error"], "internal_error");
}

#[tokio::test]
async fn should_run_semantic_and_commit_branches_concurrently() {
    // given — both branches return hits. The handler runs them in parallel
    // via `tokio::join!` and concatenates; verify BOTH reasons appear in
    // the response with the expected source_ids.
    let semantic_hits = vec![SearchHit {
        id: "doc-sem:0".into(),
        score: 0.91,
        attributes: json!({
            "source_type": "session_summary",
            "document_id": "01JS_SEM",
            "commit_sha": "sha-sem",
            "started_at": "2026-04-19T00:00:00Z",
        }),
    }];
    let vector = Arc::new(MockVectorSearchClient::new().with_hits(semantic_hits));
    let ddb = Arc::new(
        MockDdbSessionsClient::new()
            .with_sessions(vec![session_match("01JS_COMMIT", &["sha-aaa"])]),
    );
    let server = server_with_clients(vector.clone(), ddb.clone());

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "commit_shas": ["sha-aaa"],
            "k": 20
        }))
        .await;

    // then — results carry BOTH a vector and a commit hit.
    response.assert_status_ok();
    let body: Value = response.json();
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 2);
    let reasons: Vec<&str> = results
        .iter()
        .map(|r| r["reason"].as_str().unwrap())
        .collect();
    assert!(reasons.contains(&"vector"));
    assert!(reasons.contains(&"commit"));
    let source_ids: Vec<&str> = results
        .iter()
        .map(|r| r["source_id"].as_str().unwrap())
        .collect();
    assert!(source_ids.contains(&"01JS_SEM"));
    assert!(source_ids.contains(&"01JS_COMMIT"));

    // Both mock clients were invoked exactly once.
    assert_eq!(
        vector.calls().len(),
        1,
        "semantic branch must dispatch once"
    );
    assert_eq!(ddb.calls().len(), 1, "commit branch must dispatch once");
}

#[tokio::test]
async fn should_truncate_to_k_results() {
    // given — 3 semantic hits + 3 commit hits = 6 total; k=4 must truncate.
    let semantic_hits: Vec<SearchHit> = (0..3_i32)
        .map(|i| SearchHit {
            id: format!("doc{i}:0"),
            score: 0.5 + (f32::from(i16::try_from(i).unwrap())) * 0.1,
            attributes: json!({
                "source_type": "session_summary",
                "document_id": format!("01JS_SEM_{i}"),
                "commit_sha": "sha-x",
                "started_at": "2026-04-19T00:00:00Z",
            }),
        })
        .collect();
    let vector = Arc::new(MockVectorSearchClient::new().with_hits(semantic_hits));
    let ddb = Arc::new(MockDdbSessionsClient::new().with_sessions(vec![
        session_match("01JS_C1", &["sha-aaa"]),
        session_match("01JS_C2", &["sha-bbb"]),
        session_match("01JS_C3", &["sha-ccc"]),
    ]));
    let server = server_with_clients(vector, ddb);

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "commit_shas": ["sha-aaa", "sha-bbb", "sha-ccc"],
            "k": 4
        }))
        .await;

    // then
    response.assert_status_ok();
    let body: Value = response.json();
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 4, "must truncate 6 total hits down to k=4");
}

// ---------------- M3-4 merge / rerank / S3 excerpt tests ----------------

#[tokio::test]
async fn should_return_merged_results_with_excerpts_from_s3() {
    // given — one semantic hit (01JS_SEM) and one commit hit (01JS_COMMIT).
    // S3 mock seeded with bodies for both, so the response carries excerpts.
    let semantic_hits = vec![SearchHit {
        id: "01JS_SEM:0".into(),
        score: 0.91,
        attributes: json!({
            "source_type": "session_summary",
            "document_id": "01JS_SEM",
            "commit_sha": "sha-sem",
            "started_at": "2026-04-19T00:00:00Z",
        }),
    }];
    let vector = Arc::new(MockVectorSearchClient::new().with_hits(semantic_hits));
    let ddb = Arc::new(
        MockDdbSessionsClient::new()
            .with_sessions(vec![session_match("01JS_COMMIT", &["sha-aaa"])]),
    );
    let s3: Arc<dyn S3ExcerptClient> = Arc::new(
        MockS3ExcerptClient::new()
            .with_body(
                "session_summary",
                "rodesai/pachyderm",
                "01JS_SEM",
                "01JS_SEM",
                r#"{"summary":"the SEM session was about chunking"}"#,
            )
            .with_body(
                "session_summary",
                "rodesai/pachyderm",
                "01JS_COMMIT",
                "01JS_COMMIT",
                r#"{"summary":"the COMMIT session linked sha-aaa"}"#,
            ),
    );
    let server = server_with_all(vector, ddb, s3, Arc::new(MockS3RawClient::new()));

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "commit_shas": ["sha-aaa"],
            "k": 10
        }))
        .await;

    // then
    response.assert_status_ok();
    let body: Value = response.json();
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 2, "two distinct source_ids");
    let by_id: std::collections::HashMap<&str, &Value> = results
        .iter()
        .map(|r| (r["source_id"].as_str().unwrap(), r))
        .collect();
    assert_eq!(
        by_id["01JS_SEM"]["summary_excerpt"],
        "the SEM session was about chunking"
    );
    assert_eq!(
        by_id["01JS_COMMIT"]["summary_excerpt"],
        "the COMMIT session linked sha-aaa"
    );
}

#[tokio::test]
async fn should_boost_score_by_0_1_when_source_id_in_both_branches() {
    // given — semantic and commit branches BOTH hit `01JS_BOTH`. Semantic
    // score 0.5; commit coverage 1.0 (1 of 1 commits). Expected merged
    // score: max(0.5, 1.0) + 0.1 = 1.1.
    let semantic_hits = vec![SearchHit {
        id: "01JS_BOTH:0".into(),
        score: 0.5,
        attributes: json!({
            "source_type": "session_summary",
            "document_id": "01JS_BOTH",
            "commit_sha": "sha-aaa",
            "started_at": "2026-04-19T00:00:00Z",
        }),
    }];
    let vector = Arc::new(MockVectorSearchClient::new().with_hits(semantic_hits));
    let ddb = Arc::new(
        MockDdbSessionsClient::new().with_sessions(vec![session_match("01JS_BOTH", &["sha-aaa"])]),
    );
    let server = server_with_clients(vector, ddb);

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "commit_shas": ["sha-aaa"],
            "k": 10
        }))
        .await;

    // then
    response.assert_status_ok();
    let body: Value = response.json();
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 1, "must dedupe by source_id");
    assert_eq!(results[0]["source_id"], "01JS_BOTH");
    assert_eq!(results[0]["reason"], "both");
    let score = results[0]["score"].as_f64().unwrap();
    assert!(
        (score - 1.1).abs() < 1e-4,
        "expected max(0.5,1.0)+0.1 = 1.1, got {score}"
    );
}

#[tokio::test]
async fn should_fallback_to_empty_excerpt_when_s3_fetch_fails() {
    // given — one semantic hit; S3 mock configured to fail for its document_id.
    let semantic_hits = vec![SearchHit {
        id: "01JS_X:0".into(),
        score: 0.7,
        attributes: json!({
            "source_type": "session_summary",
            "document_id": "01JS_X",
            "commit_sha": "sha-x",
            "started_at": "2026-04-19T00:00:00Z",
        }),
    }];
    let vector = Arc::new(MockVectorSearchClient::new().with_hits(semantic_hits));
    let ddb = Arc::new(MockDdbSessionsClient::new());
    let s3: Arc<dyn S3ExcerptClient> =
        Arc::new(MockS3ExcerptClient::new().fail_for("01JS_X", "transient"));
    let server = server_with_all(vector, ddb, s3, Arc::new(MockS3RawClient::new()));

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "k": 5
        }))
        .await;

    // then — request still succeeds; excerpt is empty.
    response.assert_status_ok();
    let body: Value = response.json();
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(
        results[0]["summary_excerpt"], "",
        "s3 fetch failure must degrade to empty, not 500"
    );
    assert_eq!(results[0]["source_id"], "01JS_X");
}

#[tokio::test]
async fn should_honor_k_across_merged_output() {
    // given — 3 unique semantic hits (scores 0.9, 0.8, 0.7) + 3 unique
    // commit hits (coverage 1.0, 0.5, 0.5 from 1/2 commits each). With
    // k=2 the merged top-2 must be: the 1.0-coverage commit hit AND the
    // 0.9 semantic hit. The other 4 are dropped.
    let semantic_hits = vec![
        SearchHit {
            id: "01JS_SEM_A:0".into(),
            score: 0.9,
            attributes: json!({
                "source_type": "session_summary",
                "document_id": "01JS_SEM_A",
                "commit_sha": "sha-x",
                "started_at": "2026-04-19T00:00:00Z",
            }),
        },
        SearchHit {
            id: "01JS_SEM_B:0".into(),
            score: 0.8,
            attributes: json!({
                "source_type": "session_summary",
                "document_id": "01JS_SEM_B",
                "commit_sha": "sha-x",
                "started_at": "2026-04-19T00:00:00Z",
            }),
        },
        SearchHit {
            id: "01JS_SEM_C:0".into(),
            score: 0.7,
            attributes: json!({
                "source_type": "session_summary",
                "document_id": "01JS_SEM_C",
                "commit_sha": "sha-x",
                "started_at": "2026-04-19T00:00:00Z",
            }),
        },
    ];
    let vector = Arc::new(MockVectorSearchClient::new().with_hits(semantic_hits));
    let ddb = Arc::new(MockDdbSessionsClient::new().with_sessions(vec![
        session_match("01JS_FULL", &["sha-aaa", "sha-bbb"]),
        session_match("01JS_HALF_A", &["sha-aaa"]),
        session_match("01JS_HALF_B", &["sha-bbb"]),
    ]));
    let server = server_with_clients(vector, ddb);

    // when
    let response = server
        .post("/v1/context")
        .add_header("authorization", "Bearer test-secret")
        .json(&json!({
            "prompt": "x",
            "repo": "rodesai/pachyderm",
            "commit_shas": ["sha-aaa", "sha-bbb"],
            "k": 2
        }))
        .await;

    // then
    response.assert_status_ok();
    let body: Value = response.json();
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 2, "k=2 must truncate after merging");
    // Top: the 1.0-coverage commit hit; second: the 0.9 semantic hit.
    let top_ids: Vec<&str> = results
        .iter()
        .map(|r| r["source_id"].as_str().unwrap())
        .collect();
    assert!(
        top_ids.contains(&"01JS_FULL"),
        "1.0-coverage commit hit must survive truncate, got {top_ids:?}"
    );
    assert!(
        top_ids.contains(&"01JS_SEM_A"),
        "0.9 semantic hit must survive truncate, got {top_ids:?}"
    );
}
// ---------------- M3-5 secondary endpoint tests ----------------

/// A real 26-char Crockford Base32 ULID for test fixtures. Using the same
/// ULID across session/detail/S3 seeding keeps the plumbing readable.
const TEST_SESSION_ID: &str = "01JSJAW2XMEDS7RKNPMQRTV9BD";

fn session_detail(session_id: &str, repo: &str) -> SessionDetail {
    SessionDetail {
        session_id: session_id.into(),
        repo: repo.into(),
        commit_shas: vec!["sha-aaa".into()],
        started_at: "2026-04-19T00:00:00Z".into(),
        finished_at: Some("2026-04-19T01:00:00Z".into()),
        s3_prefix: Some(format!("session/{repo}/{session_id}/")),
        tags: vec!["worker-2".into()],
    }
}

fn issue_detail(repo: &str, number: u64) -> IssueDetail {
    IssueDetail {
        repo: repo.into(),
        issue_number: number,
        state: "open".into(),
        labels: vec!["bug".into()],
        updated_at: "2026-04-19T00:00:00Z".into(),
        s3_key: format!("issue/{repo}/{number}/{number}.json"),
    }
}

// ---- sessions endpoint ----

#[tokio::test]
async fn should_reject_unauth_on_get_session() {
    // given
    let server = server();

    // when — no Authorization header
    let response = server.get(&format!("/v1/sessions/{TEST_SESSION_ID}")).await;

    // then
    response.assert_status_unauthorized();
    response.assert_json(&json!({ "error": "unauthorized" }));
}

#[tokio::test]
async fn should_return_400_on_malformed_session_ulid() {
    // given — ULID validation happens BEFORE any DDB lookup.
    let server = server();

    // when — 26-char string with a lowercase `i` (invalid Crockford char).
    let response = server
        .get("/v1/sessions/01J5T4R3KXBMZ7QV9N2WG8YDHi")
        .add_header("authorization", "Bearer test-secret")
        .await;

    // then
    response.assert_status_bad_request();
    let body: Value = response.json();
    assert_eq!(body["error"], "invalid_session_id");
}

#[tokio::test]
async fn should_return_404_when_session_not_found() {
    // given — DDB mock has no seeded detail.
    let server = server();

    // when
    let response = server
        .get(&format!("/v1/sessions/{TEST_SESSION_ID}"))
        .add_header("authorization", "Bearer test-secret")
        .await;

    // then
    response.assert_status(axum::http::StatusCode::NOT_FOUND);
    let body: Value = response.json();
    assert_eq!(body["error"], "not_found");
}

#[tokio::test]
async fn should_return_session_json_when_session_exists() {
    // given — DDB row + S3 object seeded.
    let repo = "rodesai/pachyderm";
    let body_bytes = br#"{"session_id":"01JSJAW2XMEDS7RKNPMQRTV9BD","summary":"hello"}"#;
    let s3 = Arc::new(MockS3RawClient::new().with_object(
        format!("session/{repo}/{TEST_SESSION_ID}/{TEST_SESSION_ID}.json"),
        bytes::Bytes::from_static(body_bytes),
    )) as Arc<dyn S3RawClient>;
    let ddb = Arc::new(
        MockDdbSessionsClient::new()
            .with_session_details(vec![session_detail(TEST_SESSION_ID, repo)]),
    );
    let server = server_with_all(
        Arc::new(MockVectorSearchClient::new()),
        ddb,
        Arc::new(MockS3ExcerptClient::new()),
        s3,
    );

    // when
    let response = server
        .get(&format!("/v1/sessions/{TEST_SESSION_ID}"))
        .add_header("authorization", "Bearer test-secret")
        .await;

    // then
    response.assert_status_ok();
    let body: Value = response.json();
    assert_eq!(body["session_id"], TEST_SESSION_ID);
    assert_eq!(body["summary"], "hello");
}

#[tokio::test]
async fn should_stream_session_body_bytes_verbatim() {
    // given — an opaque blob of known bytes. The endpoint must not
    // re-encode, re-serialize, or otherwise perturb them.
    let repo = "rodesai/pachyderm";
    let known_bytes = br#"{"a":1,"b":[true,null,42],"c":"pachyderm"}"#;
    let s3 = Arc::new(MockS3RawClient::new().with_object(
        format!("session/{repo}/{TEST_SESSION_ID}/{TEST_SESSION_ID}.json"),
        bytes::Bytes::from_static(known_bytes),
    )) as Arc<dyn S3RawClient>;
    let ddb = Arc::new(
        MockDdbSessionsClient::new()
            .with_session_details(vec![session_detail(TEST_SESSION_ID, repo)]),
    );
    let server = server_with_all(
        Arc::new(MockVectorSearchClient::new()),
        ddb,
        Arc::new(MockS3ExcerptClient::new()),
        s3,
    );

    // when
    let response = server
        .get(&format!("/v1/sessions/{TEST_SESSION_ID}"))
        .add_header("authorization", "Bearer test-secret")
        .await;

    // then
    response.assert_status_ok();
    let out_bytes = response.as_bytes();
    assert_eq!(
        &out_bytes[..],
        &known_bytes[..],
        "response body must be byte-identical to the seeded S3 object"
    );
}

#[tokio::test]
async fn should_return_500_when_session_ddb_fails() {
    // given — DDB mock configured to fail.
    let ddb = Arc::new(MockDdbSessionsClient::new().fail("simulated DDB outage"));
    let server = server_with_clients(Arc::new(MockVectorSearchClient::new()), ddb);

    // when
    let response = server
        .get(&format!("/v1/sessions/{TEST_SESSION_ID}"))
        .add_header("authorization", "Bearer test-secret")
        .await;

    // then
    response.assert_status(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    let body: Value = response.json();
    assert_eq!(body["error"], "internal_error");
}

// ---- issues endpoint ----

#[tokio::test]
async fn should_reject_unauth_on_get_issue() {
    // given
    let server = server();

    // when — no Authorization header
    let response = server.get("/v1/issues/rodesai/pachyderm/42").await;

    // then
    response.assert_status_unauthorized();
    response.assert_json(&json!({ "error": "unauthorized" }));
}

#[tokio::test]
async fn should_return_400_on_malformed_repo_slug() {
    // given
    let server = server();

    // when — a non-numeric `issue_number` segment. Axum's typed Path
    // extractor rejects the unparseable u64 with its own 400 before
    // the handler runs.
    let response = server
        .get("/v1/issues/rodesai/pachyderm/not-a-number")
        .add_header("authorization", "Bearer test-secret")
        .await;

    // then
    response.assert_status_bad_request();
}

#[tokio::test]
async fn should_return_404_when_issue_not_found() {
    // given — no issues seeded (production default: table not populated).
    let server = server();

    // when
    let response = server
        .get("/v1/issues/rodesai/pachyderm/9999")
        .add_header("authorization", "Bearer test-secret")
        .await;

    // then
    response.assert_status(axum::http::StatusCode::NOT_FOUND);
    let body: Value = response.json();
    assert_eq!(body["error"], "not_found");
}

#[tokio::test]
async fn should_return_issue_json_when_issue_exists() {
    // given — DDB mock seeded with an issue row + S3 mock seeded with
    // the matching normalized issue JSON. Even though production's
    // HttpDdbClient stub always returns None (see issues_endpoint
    // module docs), the mock exercises the full handler flow so the
    // scaffold is wired end-to-end for when the real write-path lands.
    let repo = "rodesai/pachyderm";
    let number: u64 = 42;
    let issue = issue_detail(repo, number);
    let body_bytes = br#"{"issue_number":42,"repo":"rodesai/pachyderm","title":"hello"}"#;
    let s3 = Arc::new(
        MockS3RawClient::new()
            .with_object(issue.s3_key.clone(), bytes::Bytes::from_static(body_bytes)),
    ) as Arc<dyn S3RawClient>;
    let ddb = Arc::new(MockDdbSessionsClient::new().with_issues(vec![issue]));
    let server = server_with_all(
        Arc::new(MockVectorSearchClient::new()),
        ddb,
        Arc::new(MockS3ExcerptClient::new()),
        s3,
    );

    // when
    let response = server
        .get(&format!("/v1/issues/{repo}/{number}"))
        .add_header("authorization", "Bearer test-secret")
        .await;

    // then
    response.assert_status_ok();
    let body: Value = response.json();
    assert_eq!(body["issue_number"], 42);
    assert_eq!(body["repo"], "rodesai/pachyderm");
    assert_eq!(body["title"], "hello");
}

#[tokio::test]
async fn should_return_404_when_issue_row_present_but_s3_missing() {
    // given — DDB has the issue but S3 does not (eventual-consistency
    // window / bucket-object deletion).
    let repo = "rodesai/pachyderm";
    let number: u64 = 7;
    let issue = issue_detail(repo, number);
    let ddb = Arc::new(MockDdbSessionsClient::new().with_issues(vec![issue]));
    let server = server_with_all(
        Arc::new(MockVectorSearchClient::new()),
        ddb,
        Arc::new(MockS3ExcerptClient::new()),
        Arc::new(MockS3RawClient::new()),
    );

    // when
    let response = server
        .get(&format!("/v1/issues/{repo}/{number}"))
        .add_header("authorization", "Bearer test-secret")
        .await;

    // then
    response.assert_status(axum::http::StatusCode::NOT_FOUND);
    let body: Value = response.json();
    assert_eq!(body["error"], "not_found");
}

#[tokio::test]
async fn should_return_500_when_issues_ddb_fails() {
    // given
    let ddb = Arc::new(MockDdbSessionsClient::new().fail("simulated DDB outage"));
    let server = server_with_clients(Arc::new(MockVectorSearchClient::new()), ddb);

    // when
    let response = server
        .get("/v1/issues/rodesai/pachyderm/1")
        .add_header("authorization", "Bearer test-secret")
        .await;

    // then
    response.assert_status(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    let body: Value = response.json();
    assert_eq!(body["error"], "internal_error");
}
