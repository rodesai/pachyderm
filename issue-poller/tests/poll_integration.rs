//! Integration tests for the poll loop. Uses `wiremock` so no real network
//! traffic leaves the process — hitting real GitHub in CI is banned.

use std::path::PathBuf;
use std::sync::Arc;

use reqwest::Url;
use serde_json::{json, Value};
use tempfile::tempdir;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use issue_poller::client::GithubClient;
use issue_poller::poll::{self, PollConfig};
use issue_poller::sink::{FileSink, MockSink};

fn issue(n: u64, updated: &str, include_pr_marker: bool) -> Value {
    let mut v = json!({
        "number": n,
        "title": format!("issue {n}"),
        "body": "some body",
        "state": "open",
        "user": { "login": "alice" },
        "labels": [],
        "assignees": [],
        "created_at": "2026-04-01T00:00:00Z",
        "updated_at": updated,
        "closed_at": null,
        "html_url": format!("https://github.com/owner/name/issues/{n}")
    });
    if include_pr_marker {
        v.as_object_mut()
            .unwrap()
            .insert("pull_request".to_owned(), json!({ "url": "..." }));
    }
    v
}

fn build_client(server: &MockServer) -> GithubClient {
    let base = Url::parse(&format!("{}/", server.uri())).unwrap();
    GithubClient::with_base("ghp_test_token".to_owned(), base).unwrap()
}

fn wm_path(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("wm.watermark")
}

#[tokio::test]
async fn should_advance_watermark_on_success() {
    // given: two issues on page=1, empty on page=2. highest updated_at is
    // the later of the two.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/owner/name/issues"))
        .and(query_param("page", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(vec![
            issue(1, "2026-04-01T00:00:00Z", false),
            issue(2, "2026-04-19T10:30:00Z", false),
        ]))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/owner/name/issues"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(Vec::<Value>::new()))
        .mount(&server)
        .await;

    let dir = tempdir().unwrap();
    let wm = wm_path(&dir);
    let sink = MockSink::new();
    let sink_handle = sink.clone();

    // per_page=2 matches exactly the number of issues on page 1 so we
    // actually fetch page 2 (instead of short-circuiting on a partial page).
    let cfg = PollConfig {
        client: build_client(&server),
        repo: "owner/name".to_owned(),
        watermark_path: wm.clone(),
        per_page: 2,
        max_pages: 10,
        dry_run: false,
        sink: Arc::new(sink),
    };

    // when
    let stats = poll::run(cfg).await.unwrap();

    // then
    assert_eq!(stats.issues_emitted, 2);
    assert_eq!(stats.pages_fetched, 2);
    assert_eq!(sink_handle.calls().len(), 2);
    let content = std::fs::read_to_string(&wm).unwrap();
    assert_eq!(content.trim(), "2026-04-19T10:30:00Z");
}

#[tokio::test]
async fn should_not_advance_watermark_in_dry_run() {
    // given
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/owner/name/issues"))
        .and(query_param("page", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(vec![issue(
            1,
            "2026-04-19T10:30:00Z",
            false,
        )]))
        .mount(&server)
        .await;
    // page 2 empty
    Mock::given(method("GET"))
        .and(path("/repos/owner/name/issues"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(Vec::<Value>::new()))
        .mount(&server)
        .await;

    let dir = tempdir().unwrap();
    let wm = wm_path(&dir);
    let sink = MockSink::new();

    let cfg = PollConfig {
        client: build_client(&server),
        repo: "owner/name".to_owned(),
        watermark_path: wm.clone(),
        per_page: 100,
        max_pages: 10,
        dry_run: true,
        sink: Arc::new(sink),
    };

    // when
    let stats = poll::run(cfg).await.unwrap();

    // then
    assert_eq!(stats.issues_emitted, 1);
    assert!(!wm.exists(), "watermark must not be written on dry-run");
}

#[tokio::test]
async fn should_emit_jsonl_to_output_sink() {
    // given
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/owner/name/issues"))
        .and(query_param("page", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(vec![
            issue(1, "2026-04-19T09:00:00Z", false),
            issue(2, "2026-04-19T10:30:00Z", false),
        ]))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/owner/name/issues"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(Vec::<Value>::new()))
        .mount(&server)
        .await;

    let dir = tempdir().unwrap();
    let out_path = dir.path().join("out.jsonl");
    let wm = wm_path(&dir);

    let sink = FileSink::file(out_path.clone()).unwrap();

    let cfg = PollConfig {
        client: build_client(&server),
        repo: "owner/name".to_owned(),
        watermark_path: wm,
        per_page: 100,
        max_pages: 10,
        dry_run: false,
        sink: Arc::new(sink),
    };

    // when
    let _stats = poll::run(cfg).await.unwrap();

    // then: file exists, two JSONL lines, each parses to an object with our
    // canonical fields.
    let contents = std::fs::read_to_string(&out_path).unwrap();
    let lines: Vec<_> = contents.lines().collect();
    assert_eq!(lines.len(), 2);
    for line in lines {
        let v: Value = serde_json::from_str(line).unwrap();
        assert!(v.get("issue_number").is_some());
        assert!(v.get("dedupe_key").is_some());
        assert_eq!(v.get("repo").and_then(Value::as_str), Some("owner/name"));
    }
}

#[tokio::test]
async fn should_skip_pull_requests() {
    // given: page=1 has one real issue + one PR; only the issue is emitted.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/owner/name/issues"))
        .and(query_param("page", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(vec![
            issue(1, "2026-04-19T09:00:00Z", false),
            issue(2, "2026-04-19T10:30:00Z", true), // PR
        ]))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/owner/name/issues"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(Vec::<Value>::new()))
        .mount(&server)
        .await;

    let dir = tempdir().unwrap();
    let wm = wm_path(&dir);
    let sink = MockSink::new();
    let sink_handle = sink.clone();

    let cfg = PollConfig {
        client: build_client(&server),
        repo: "owner/name".to_owned(),
        watermark_path: wm,
        per_page: 100,
        max_pages: 10,
        dry_run: false,
        sink: Arc::new(sink),
    };

    // when
    let stats = poll::run(cfg).await.unwrap();

    // then
    assert_eq!(stats.issues_emitted, 1);
    assert_eq!(stats.pull_requests_skipped, 1);
    let items = sink_handle.calls();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].issue_number, 1);
}
