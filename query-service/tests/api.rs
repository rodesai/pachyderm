use axum_test::TestServer;
use query_service::types::ContextResult;
use query_service::{router_with_state, AuthState};
use serde_json::json;

fn server() -> TestServer {
    // given: a router wired with a known test secret (no process env)
    let app = router_with_state(AuthState::new("test-secret"));
    TestServer::new(app).expect("build TestServer")
}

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
    // given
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
