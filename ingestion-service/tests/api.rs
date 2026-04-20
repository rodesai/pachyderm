use std::sync::Arc;

use axum_test::TestServer;
use bytes::Bytes;
use ingestion_service::{
    auth::AuthState,
    ingestor::{MockIngestor, RecallIngestor},
    router_with_state,
    sessions::IngestorState,
    types::{MAX_SESSION_TARBALL_BYTES, SESSION_ID_HEADER},
};
use serde_json::{json, Value};

const VALID_SESSION_ID: &str = "01JSC1W1RCHWATKPBQMPRNVF0B";

fn default_state() -> IngestorState {
    let auth = AuthState::new("test-secret");
    let ingestor: Arc<dyn RecallIngestor> = Arc::new(MockIngestor::new());
    IngestorState::new(auth, ingestor, "rodesai/pachyderm")
}

fn server() -> TestServer {
    // given: a router wired with a known test secret + a MockIngestor that
    // succeeds on every call (no process env, no real opendata-ingest).
    TestServer::new(router_with_state(default_state())).expect("build TestServer")
}

fn server_with_state(state: IngestorState) -> TestServer {
    TestServer::new(router_with_state(state)).expect("build TestServer")
}

/// 4-byte gzip-magic prefix is enough to satisfy `looks_like_tarball`.
fn gzip_body() -> Bytes {
    let mut v = Vec::with_capacity(16);
    v.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x00]);
    v.extend_from_slice(b"payload");
    Bytes::from(v)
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

// ----- POST /v1/sessions (M1-3) -----

#[tokio::test]
async fn should_accept_valid_tarball_session_and_return_202() {
    // given: a server backed by a MockIngestor we can inspect post-call
    let auth = AuthState::new("test-secret");
    let mock = Arc::new(MockIngestor::new());
    let state = IngestorState::new(auth, mock.clone(), "rodesai/pachyderm");
    let server = server_with_state(state);
    let body = gzip_body();

    // when
    let response = server
        .post("/v1/sessions")
        .add_header("authorization", "Bearer test-secret")
        .add_header(SESSION_ID_HEADER, VALID_SESSION_ID)
        .add_header("content-type", "application/octet-stream")
        .bytes(body.clone())
        .await;

    // then
    response.assert_status(axum::http::StatusCode::ACCEPTED);
    let parsed: Value = response.json();
    assert_eq!(parsed["status"], "accepted");
    assert_eq!(parsed["session_id"], VALID_SESSION_ID);
    let doc_id = parsed["document_id"]
        .as_str()
        .expect("document_id is a string");
    assert_eq!(doc_id.len(), 26, "document_id should be a ULID");

    // and: the mock recorded the call with the right metadata
    let calls = mock.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(&calls[0].0[..], &body[..]);
    let meta = &calls[0].1;
    assert_eq!(meta.type_, "session");
    assert_eq!(meta.repo, "rodesai/pachyderm");
    assert_eq!(meta.source_id, VALID_SESSION_ID);
    assert_eq!(meta.document_id, doc_id);
}

#[tokio::test]
async fn should_return_400_on_missing_session_id_header() {
    // given
    let server = server();

    // when: no X-Recall-Session-Id header
    let response = server
        .post("/v1/sessions")
        .add_header("authorization", "Bearer test-secret")
        .bytes(gzip_body())
        .await;

    // then
    response.assert_status_bad_request();
    let body: Value = response.json();
    assert_eq!(body["error"], "invalid_request");
    assert!(
        body["reason"]
            .as_str()
            .unwrap_or_default()
            .contains(SESSION_ID_HEADER),
        "reason should mention the session-id header, got: {body}"
    );
}

#[tokio::test]
async fn should_return_400_on_malformed_session_id_header() {
    // given: "I" is not a valid Crockford Base32 char
    let server = server();

    // when
    let response = server
        .post("/v1/sessions")
        .add_header("authorization", "Bearer test-secret")
        .add_header(SESSION_ID_HEADER, "01JSC1W1RCHWATKPBQMPRNVFIB")
        .bytes(gzip_body())
        .await;

    // then
    response.assert_status_bad_request();
    let body: Value = response.json();
    assert_eq!(body["error"], "invalid_request");
    assert!(
        body["reason"].as_str().unwrap_or_default().contains("ULID"),
        "reason should mention ULID, got: {body}"
    );
}

#[tokio::test]
async fn should_return_400_on_non_tarball_body() {
    // given: body is plain JSON, not a tarball
    let server = server();

    // when
    let response = server
        .post("/v1/sessions")
        .add_header("authorization", "Bearer test-secret")
        .add_header(SESSION_ID_HEADER, VALID_SESSION_ID)
        .bytes(Bytes::from_static(b"{\"not\":\"a tarball\"}"))
        .await;

    // then
    response.assert_status_bad_request();
    let body: Value = response.json();
    assert_eq!(body["error"], "invalid_request");
    assert!(
        body["reason"]
            .as_str()
            .unwrap_or_default()
            .contains("tarball"),
        "reason should mention tarball, got: {body}"
    );
}

#[tokio::test]
async fn should_return_413_on_body_over_64_mib() {
    // given: body pretending to be a gzip, 64 MiB + 1 byte
    let server = server();
    let mut body = vec![0x1f, 0x8b];
    body.resize(MAX_SESSION_TARBALL_BYTES + 1, 0);

    // when
    let response = server
        .post("/v1/sessions")
        .add_header("authorization", "Bearer test-secret")
        .add_header(SESSION_ID_HEADER, VALID_SESSION_ID)
        .bytes(Bytes::from(body))
        .await;

    // then
    response.assert_status(axum::http::StatusCode::PAYLOAD_TOO_LARGE);
    let parsed: Value = response.json();
    assert_eq!(parsed["error"], "invalid_request");
}

#[tokio::test]
async fn should_return_401_on_ingest_without_auth() {
    // given
    let server = server();

    // when: auth header missing entirely
    let response = server
        .post("/v1/sessions")
        .add_header(SESSION_ID_HEADER, VALID_SESSION_ID)
        .bytes(gzip_body())
        .await;

    // then
    response.assert_status_unauthorized();
    response.assert_json(&json!({ "error": "unauthorized" }));
}

#[tokio::test]
async fn should_return_500_when_ingestor_fails() {
    // given: mock configured to return Err
    let auth = AuthState::new("test-secret");
    let mock = Arc::new(MockIngestor::new().fail_with("simulated backend outage"));
    let state = IngestorState::new(auth, mock, "rodesai/pachyderm");
    let server = server_with_state(state);

    // when
    let response = server
        .post("/v1/sessions")
        .add_header("authorization", "Bearer test-secret")
        .add_header(SESSION_ID_HEADER, VALID_SESSION_ID)
        .bytes(gzip_body())
        .await;

    // then: 500 with generic error body; the `simulated backend outage`
    // detail must NOT leak to the client.
    response.assert_status(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    let parsed: Value = response.json();
    assert_eq!(parsed["error"], "ingest_failed");
    assert!(
        !parsed.to_string().contains("simulated backend outage"),
        "internal error string must not leak: {parsed}"
    );
}

// ----- POST /v1/issues (M4-2b) -----
//
// M4-2a landed the endpoint skeleton + typed request + 501 stub. M4-2b
// flipped the handler to real wiring through `RecallIngestor::ingest_issue`;
// the tests below assert the 202 success path, the 400 validation paths
// (unchanged from M4-2a), and the 500 backend-failure path.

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
async fn should_return_202_on_issues_with_valid_payload() {
    // given: a server backed by a MockIngestor we can inspect post-call
    let auth = AuthState::new("test-secret");
    let mock = Arc::new(MockIngestor::new());
    let state = IngestorState::new(auth, mock.clone(), "rodesai/pachyderm");
    let server = server_with_state(state);

    // when
    let response = server
        .post("/v1/issues")
        .add_header("authorization", "Bearer test-secret")
        .json(&valid_issue_payload())
        .await;

    // then
    response.assert_status(axum::http::StatusCode::ACCEPTED);
    let parsed: Value = response.json();
    assert_eq!(parsed["status"], "accepted");
    assert_eq!(parsed["repo"], "owner/name");
    assert_eq!(parsed["issue_number"], 1);
    let doc_id = parsed["document_id"]
        .as_str()
        .expect("document_id is a string");
    assert_eq!(doc_id.len(), 26, "document_id should be a ULID");

    // and: the mock recorded exactly one issue call with the expected shape
    let calls = mock.issue_calls();
    assert_eq!(calls.len(), 1, "exactly one issue call expected");
    assert_eq!(calls[0].1.repo, "owner/name");
    assert_eq!(calls[0].1.issue_number, 1);
    assert!(
        calls[0].1.ingestion_time_ms > 0,
        "ingestion_time_ms should be a real timestamp"
    );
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

    // then: validation passes → 202 Accepted
    response.assert_status(axum::http::StatusCode::ACCEPTED);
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

    // then: validation passes → 202 Accepted
    response.assert_status(axum::http::StatusCode::ACCEPTED);
}

#[tokio::test]
async fn should_return_500_when_issues_ingestor_fails() {
    // given: mock configured to fail on `ingest_issue` (session path unaffected)
    let auth = AuthState::new("test-secret");
    let mock = Arc::new(MockIngestor::new().fail_issues_with("issue backend blew up"));
    let state = IngestorState::new(auth, mock, "rodesai/pachyderm");
    let server = server_with_state(state);

    // when
    let response = server
        .post("/v1/issues")
        .add_header("authorization", "Bearer test-secret")
        .json(&valid_issue_payload())
        .await;

    // then: 500 with generic body; the internal detail must NOT leak.
    response.assert_status(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    let parsed: Value = response.json();
    assert_eq!(parsed["error"], "ingest_failed");
    assert!(
        !parsed.to_string().contains("issue backend blew up"),
        "internal error string must not leak: {parsed}"
    );
}

#[tokio::test]
async fn should_store_normalized_issue_json_in_ingestor_call() {
    // given: mock we can inspect post-call + payload with extra unknown keys
    // that must NOT appear in the stored bytes (the handler re-serializes
    // through the typed struct, which drops unknown fields).
    let auth = AuthState::new("test-secret");
    let mock = Arc::new(MockIngestor::new());
    let state = IngestorState::new(auth, mock.clone(), "rodesai/pachyderm");
    let server = server_with_state(state);

    let mut payload = valid_issue_payload();
    // Add an unknown field — serde deserialization ignores it, and since we
    // re-serialize from the typed struct the stored JSON must NOT contain it.
    payload["unknown_extra_field"] = json!("should be dropped");

    // when
    let response = server
        .post("/v1/issues")
        .add_header("authorization", "Bearer test-secret")
        .json(&payload)
        .await;

    // then: 202 and the stored bytes parse to the same shape as the client sent
    response.assert_status(axum::http::StatusCode::ACCEPTED);
    let calls = mock.issue_calls();
    assert_eq!(calls.len(), 1);
    let stored: Value =
        serde_json::from_slice(&calls[0].0).expect("stored bytes must be valid JSON");

    assert_eq!(stored["issue_number"], 1);
    assert_eq!(stored["repo"], "owner/name");
    assert_eq!(stored["title"], "hello");
    assert_eq!(stored["state"], "open");
    assert_eq!(stored["author"], "alice");
    assert_eq!(stored["created_at"], "2026-04-19T00:00:00Z");
    assert_eq!(stored["updated_at"], "2026-04-19T00:00:00Z");
    assert_eq!(stored["dedupe_key"], "owner/name#1@2026-04-19T00:00:00Z");
    assert_eq!(stored["html_url"], "https://github.com/owner/name/issues/1");
    // The unknown field must NOT round-trip through the handler.
    assert!(
        stored.get("unknown_extra_field").is_none(),
        "unknown fields must be dropped by the handler: {stored}"
    );
}

#[tokio::test]
async fn should_include_document_id_in_202_response() {
    // given
    let server = server();

    // when
    let response = server
        .post("/v1/issues")
        .add_header("authorization", "Bearer test-secret")
        .json(&valid_issue_payload())
        .await;

    // then
    response.assert_status(axum::http::StatusCode::ACCEPTED);
    let parsed: Value = response.json();
    let doc_id = parsed["document_id"]
        .as_str()
        .expect("document_id is a string");
    assert_eq!(doc_id.len(), 26, "document_id should be a 26-char ULID");
    // Crockford Base32 alphabet excludes I, L, O, U.
    for c in doc_id.chars() {
        assert!(
            !matches!(c, 'I' | 'L' | 'O' | 'U' | 'i' | 'l' | 'o' | 'u'),
            "document_id {doc_id:?} contains forbidden Crockford char {c:?}"
        );
    }
}
