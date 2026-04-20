//! Integration tests for the `HttpSink` — exercises the end-to-end
//! reqwest path against a `wiremock` server. No real ingestion service is
//! touched (that's explicitly out of scope for Phase 1 CI).

use std::time::Duration;

use issue_poller::normalize::NormalizedIssue;
use issue_poller::sink::{HttpSink, IssueSink, SinkError};
use reqwest::Url;
use serde_json::Value;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn sample_issue() -> NormalizedIssue {
    NormalizedIssue {
        issue_number: 42,
        repo: "owner/name".into(),
        title: "Serializer crashes on empty input".into(),
        body: "Steps to reproduce:\n1. ...".into(),
        state: "closed".into(),
        labels: vec!["bug".into(), "p1".into()],
        assignees: vec!["alice".into(), "carol".into()],
        author: "bob".into(),
        created_at: "2026-04-01T09:00:00Z".into(),
        updated_at: "2026-04-18T11:30:00Z".into(),
        closed_at: Some("2026-04-18T11:30:00Z".into()),
        html_url: "https://github.com/owner/name/issues/42".into(),
        dedupe_key: "owner/name#42@2026-04-18T11:30:00Z".into(),
    }
}

fn build_sink(server: &MockServer, secret: &str, timeout: Duration) -> HttpSink {
    let endpoint = Url::parse(&format!("{}/", server.uri())).unwrap();
    HttpSink::new(endpoint, secret.to_owned(), timeout)
}

#[tokio::test]
async fn should_post_issue_to_ingestion_endpoint_with_auth() {
    // given: a mock that only matches on POST /v1/issues with the right
    // Authorization and Content-Type.
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/issues"))
        .and(header("authorization", "Bearer test-secret"))
        .and(header("content-type", "application/json"))
        .respond_with(ResponseTemplate::new(202).set_body_json(serde_json::json!({
            "status": "accepted",
            "document_id": "doc-xyz"
        })))
        .mount(&server)
        .await;
    let sink = build_sink(&server, "test-secret", Duration::from_secs(5));

    // when
    let result = sink.write(&sample_issue()).await;

    // then
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[tokio::test]
async fn should_fail_on_401_from_ingestion() {
    // given
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/issues"))
        .respond_with(ResponseTemplate::new(401).set_body_string("unauthorized"))
        .mount(&server)
        .await;
    let sink = build_sink(&server, "bad-secret", Duration::from_secs(5));

    // when
    let err = sink
        .write(&sample_issue())
        .await
        .expect_err("401 must be surfaced as an error");

    // then
    match err {
        SinkError::Upstream { status, body } => {
            assert_eq!(status, 401);
            assert!(body.contains("unauthorized"), "body was {body:?}");
        }
        other => panic!("expected Upstream, got {other:?}"),
    }
}

#[tokio::test]
async fn should_fail_on_500_from_ingestion() {
    // given
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/issues"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;
    let sink = build_sink(&server, "s", Duration::from_secs(5));

    // when
    let err = sink
        .write(&sample_issue())
        .await
        .expect_err("500 must be surfaced as an error");

    // then
    match err {
        SinkError::Upstream { status, body } => {
            assert_eq!(status, 500);
            assert_eq!(body, "boom");
        }
        other => panic!("expected Upstream, got {other:?}"),
    }
}

#[tokio::test]
async fn should_fail_on_timeout() {
    // given: the server delays the response longer than the client
    // timeout so the reqwest call times out before the body is read.
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/issues"))
        .respond_with(ResponseTemplate::new(202).set_delay(Duration::from_millis(1_000)))
        .mount(&server)
        .await;
    let sink = build_sink(&server, "s", Duration::from_millis(100));

    // when
    let err = sink
        .write(&sample_issue())
        .await
        .expect_err("timeout must be surfaced as an error");

    // then: a transport error (reqwest::Error::is_timeout is true). We
    // don't assert `is_timeout` directly since that's a reqwest-internal
    // classification; a `Transport` variant is enough contract.
    assert!(
        matches!(err, SinkError::Transport(_)),
        "expected Transport, got {err:?}"
    );
}

#[tokio::test]
async fn should_serialize_issue_to_ingestion_service_contract_shape() {
    // given: a mock that matches any POST to the endpoint and echoes 202;
    // we use wiremock's `received_requests` to inspect the body afterwards.
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/issues"))
        .respond_with(ResponseTemplate::new(202))
        .mount(&server)
        .await;
    let sink = build_sink(&server, "s", Duration::from_secs(5));
    let issue = sample_issue();

    // when
    sink.write(&issue).await.unwrap();

    // then: exactly one received request, and its JSON body contains
    // every field documented in `IssueIngestRequest` (PLAN §3.3).
    let reqs = server.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1, "expected exactly one POST");
    let body: Value = serde_json::from_slice(&reqs[0].body).unwrap();

    assert_eq!(body["issue_number"], 42);
    assert_eq!(body["repo"], "owner/name");
    assert_eq!(body["title"], "Serializer crashes on empty input");
    // state serializes as the lowercase string "open"/"closed" — exactly
    // what `IssueIngestRequest::state` (an enum with `rename_all =
    // "lowercase"`) deserializes back from.
    assert_eq!(body["state"], "closed");
    assert_eq!(
        body["labels"],
        serde_json::json!(["bug".to_string(), "p1".to_string()])
    );
    assert_eq!(
        body["assignees"],
        serde_json::json!(["alice".to_string(), "carol".to_string()])
    );
    assert_eq!(body["author"], "bob");
    assert_eq!(body["created_at"], "2026-04-01T09:00:00Z");
    assert_eq!(body["updated_at"], "2026-04-18T11:30:00Z");
    assert_eq!(body["closed_at"], "2026-04-18T11:30:00Z");
    assert_eq!(body["html_url"], "https://github.com/owner/name/issues/42");
    assert_eq!(body["dedupe_key"], "owner/name#42@2026-04-18T11:30:00Z");
}

#[tokio::test]
async fn should_include_auth_bearer_header() {
    // given: a mock that ONLY matches if the auth header is exactly
    // "Bearer secret-123".
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/issues"))
        .and(header("authorization", "Bearer secret-123"))
        .respond_with(ResponseTemplate::new(202))
        .mount(&server)
        .await;
    let sink = build_sink(&server, "secret-123", Duration::from_secs(5));

    // when
    let result = sink.write(&sample_issue()).await;

    // then: the match fired, so the header was set correctly.
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[tokio::test]
async fn should_fail_when_http_sink_endpoint_unreachable() {
    // given: a URL on a port we know nothing listens on. We use a TcpListener
    // to grab a local port, then drop it before building the sink — so the
    // connect will be refused.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);

    let endpoint = Url::parse(&format!("http://{addr}/")).unwrap();
    let sink = HttpSink::new(endpoint, "s".to_owned(), Duration::from_secs(2));

    // when
    let err = sink
        .write(&sample_issue())
        .await
        .expect_err("unreachable endpoint must return an error");

    // then: a transport-level failure, not an Upstream variant (which
    // implies we talked to some server and got a status).
    assert!(
        matches!(err, SinkError::Transport(_)),
        "expected Transport, got {err:?}"
    );
}
