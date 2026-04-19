use axum_test::TestServer;
use ingestion_service::{auth::AuthState, router_with_state};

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
async fn should_return_401_on_protected_route_with_missing_auth() {
    // given
    let server = server();

    // when
    let response = server.post("/v1/sessions").await;

    // then
    response.assert_status_unauthorized();
    response.assert_json(&serde_json::json!({ "error": "unauthorized" }));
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
    response.assert_json(&serde_json::json!({ "error": "unauthorized" }));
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
    response.assert_json(&serde_json::json!({ "error": "unauthorized" }));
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
    response.assert_json(&serde_json::json!({
        "status": "not_implemented",
        "task": "M1-3",
    }));
}
