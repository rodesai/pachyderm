use axum_test::TestServer;
use ingestion_service::{auth::AuthState, router_with_state};
use serde_json::{json, Value};

fn server() -> TestServer {
    // given: a router wired with a known test secret (no process env)
    let app = router_with_state(AuthState::new("test-secret"));
    TestServer::new(app).expect("build TestServer")
}

fn valid_issue_payload() -> Value {
    json!({
        "issue_number": 1,
        "repo": "owner/name",
        "title": "hello",
        "body": "",
        "state": "open",
        "labels": [],
        "assignees": [],
        "author": "alice",
        "created_at": "2026-04-19T00:00:00Z",
        "updated_at": "2026-04-19T00:00:00Z",
        "closed_at": null,
        "html_url": "https://github.com/owner/name/issues/1",
        "dedupe_key": "owner/name#1@2026-04-19T00:00:00Z"
    })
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
async fn should_return_401_on_protected_route_with_missing_auth() {
    // given
    let server = server();

    // when
    let response = server.post("/v1/sessions").await;

    // then
    response.assert_status_unauthorized();
    response.assert_json(&json!({ "error": "unauthorized" }));
}

#[tokio::test]
async fn should_return_401_on_protected_route_with_wrong_secret() {
    // given
    let server = server();

    // when
    let response = server
        .post("/v1/sessions")
        .add_header("authorization", "Bearer not-the-secret")
        .await;

    // then
    response.assert_status_unauthorized();
    response.assert_json(&json!({ "error": "unauthorized" }));
}

#[tokio::test]
async fn should_return_401_on_malformed_auth_header() {
    // given
    let server = server();

    // when
    let response = server
        .post("/v1/sessions")
        .add_header("authorization", "x")
        .await;

    // then
    response.assert_status_unauthorized();
    response.assert_json(&json!({ "error": "unauthorized" }));
}

#[tokio::test]
async fn should_return_501_on_sessions_stub_with_valid_auth() {
    // given
    let server = server();

    // when
    let response = server
        .post("/v1/sessions")
        .add_header("authorization", "Bearer test-secret")
        .await;

    // then
    response.assert_status(axum::http::StatusCode::NOT_IMPLEMENTED);
    response.assert_json(&json!({
        "status": "not_implemented",
        "task": "M1-3",
    }));
}

// ----- POST /v1/issues (M4-2a) -----

#[tokio::test]
async fn should_return_401_on_issues_without_auth() {
    // given
    let server = server();

    // when
    let response = server.post("/v1/issues").json(&valid_issue_payload()).await;

    // then
    response.assert_status_unauthorized();
    response.assert_json(&json!({ "error": "unauthorized" }));
}

#[tokio::test]
async fn should_return_401_on_issues_with_wrong_secret() {
    // given
    let server = server();

    // when
    let response = server
        .post("/v1/issues")
        .add_header("authorization", "Bearer not-the-secret")
        .json(&valid_issue_payload())
        .await;

    // then
    response.assert_status_unauthorized();
    response.assert_json(&json!({ "error": "unauthorized" }));
}

#[tokio::test]
async fn should_return_501_on_issues_stub_with_valid_payload() {
    // given
    let server = server();

    // when
    let response = server
        .post("/v1/issues")
        .add_header("authorization", "Bearer test-secret")
        .json(&valid_issue_payload())
        .await;

    // then
    response.assert_status(axum::http::StatusCode::NOT_IMPLEMENTED);
    response.assert_json(&json!({
        "status": "not_implemented",
        "task": "M4-2b",
    }));
}

#[tokio::test]
async fn should_return_400_on_missing_title() {
    // given: title is blank
    let server = server();
    let mut payload = valid_issue_payload();
    payload["title"] = json!("");

    // when
    let response = server
        .post("/v1/issues")
        .add_header("authorization", "Bearer test-secret")
        .json(&payload)
        .await;

    // then
    response.assert_status_bad_request();
    let body: Value = response.json();
    assert_eq!(body["error"], "invalid_request");
    assert!(
        body["reason"]
            .as_str()
            .unwrap_or_default()
            .contains("title"),
        "reason should mention title, got: {body}"
    );
}

#[tokio::test]
async fn should_return_400_on_malformed_repo() {
    // given: repo lacks the `owner/name` shape
    let server = server();
    let mut payload = valid_issue_payload();
    payload["repo"] = json!("not-a-repo");
    payload["dedupe_key"] = json!("not-a-repo#1@2026-04-19T00:00:00Z");

    // when
    let response = server
        .post("/v1/issues")
        .add_header("authorization", "Bearer test-secret")
        .json(&payload)
        .await;

    // then
    response.assert_status_bad_request();
    let body: Value = response.json();
    assert_eq!(body["error"], "invalid_request");
    assert!(
        body["reason"].as_str().unwrap_or_default().contains("repo"),
        "reason should mention repo, got: {body}"
    );
}

#[tokio::test]
async fn should_return_400_on_invalid_timestamps() {
    // given: created_at is not RFC 3339
    let server = server();
    let mut payload = valid_issue_payload();
    payload["created_at"] = json!("yesterday");

    // when
    let response = server
        .post("/v1/issues")
        .add_header("authorization", "Bearer test-secret")
        .json(&payload)
        .await;

    // then
    response.assert_status_bad_request();
    let body: Value = response.json();
    assert_eq!(body["error"], "invalid_request");
    assert!(
        body["reason"]
            .as_str()
            .unwrap_or_default()
            .contains("created_at"),
        "reason should mention created_at, got: {body}"
    );
}

#[tokio::test]
async fn should_return_400_when_dedupe_key_does_not_match_components() {
    // given: dedupe_key disagrees with issue_number
    let server = server();
    let mut payload = valid_issue_payload();
    payload["dedupe_key"] = json!("owner/name#999@2026-04-19T00:00:00Z");

    // when
    let response = server
        .post("/v1/issues")
        .add_header("authorization", "Bearer test-secret")
        .json(&payload)
        .await;

    // then
    response.assert_status_bad_request();
    let body: Value = response.json();
    assert_eq!(body["error"], "invalid_request");
    assert!(
        body["reason"]
            .as_str()
            .unwrap_or_default()
            .contains("dedupe_key"),
        "reason should mention dedupe_key, got: {body}"
    );
}

#[tokio::test]
async fn should_accept_optional_closed_at_as_null() {
    // given: explicit null is the wire shape the poller emits for open issues
    let server = server();
    let mut payload = valid_issue_payload();
    payload["closed_at"] = Value::Null;

    // when
    let response = server
        .post("/v1/issues")
        .add_header("authorization", "Bearer test-secret")
        .json(&payload)
        .await;

    // then: validation passes → stub 501
    response.assert_status(axum::http::StatusCode::NOT_IMPLEMENTED);
}

#[tokio::test]
async fn should_accept_empty_labels_and_assignees_via_serde_default() {
    // given: caller omits `labels` and `assignees` entirely; serde(default) supplies []
    let server = server();
    let payload = json!({
        "issue_number": 1,
        "repo": "owner/name",
        "title": "hello",
        "state": "open",
        "author": "alice",
        "created_at": "2026-04-19T00:00:00Z",
        "updated_at": "2026-04-19T00:00:00Z",
        "html_url": "https://github.com/owner/name/issues/1",
        "dedupe_key": "owner/name#1@2026-04-19T00:00:00Z"
    });

    // when
    let response = server
        .post("/v1/issues")
        .add_header("authorization", "Bearer test-secret")
        .json(&payload)
        .await;

    // then: validation passes → stub 501
    response.assert_status(axum::http::StatusCode::NOT_IMPLEMENTED);
}
