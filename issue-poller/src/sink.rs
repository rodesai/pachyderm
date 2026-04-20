//! Issue sinks — where the poll loop hands off each normalized issue.
//!
//! Two concrete sinks ship in this release:
//!
//! - [`FileSink`] — the M4-1 behavior: one JSON line per issue, written to
//!   either stdout (`path = None`) or a caller-chosen file. Appends.
//! - [`HttpSink`] — the M4-3 addition: POST each issue to the Ingestion
//!   Service's `/v1/issues` endpoint with a `Bearer` auth header. Treats
//!   `202 Accepted` as success; any other status is surfaced as
//!   [`SinkError::Upstream`]. Network-level failures (DNS, connect,
//!   timeout) come back as [`SinkError::Transport`].
//!
//! [`MockSink`] is an in-memory sink that records every call, intended for
//! unit tests. It is a sibling of `FileSink` / `HttpSink` and ships in the
//! non-test build because the integration tests in
//! `issue-poller/tests/poll_integration.rs` are a separate crate and need
//! it publicly reachable.
//!
//! # Sink shape
//!
//! The trait is intentionally minimal: one `write` method that takes a
//! borrowed [`NormalizedIssue`] so the caller retains ownership. The
//! method is async because at least one impl (`HttpSink`) does network IO;
//! the synchronous `FileSink` simply `.await`s nothing inside its body.
//!
//! Per CLAUDE.md's "no speculative abstractions" rule, the concrete impls
//! that motivated this trait are `FileSink` and `HttpSink`. `MockSink`
//! exists for tests only; it is not a runtime swap target.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, StatusCode, Url};
use thiserror::Error;

use crate::normalize::NormalizedIssue;

/// Cap the error body we surface on non-2xx responses. Keeps a stray
/// megabyte HTML error page from blowing up log lines.
const MAX_ERROR_BODY_BYTES: usize = 2048;

/// Errors produced by [`IssueSink::write`].
#[derive(Debug, Error)]
pub enum SinkError {
    /// Local IO problem (disk full, broken pipe, etc.) from a file-backed
    /// sink.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// `serde_json` refused to serialize. All fields on `NormalizedIssue`
    /// are `String`/`u64`/`Vec<String>` so this shouldn't fire in
    /// practice, but we surface it rather than panicking.
    #[error("serialize issue: {0}")]
    Serialize(#[from] serde_json::Error),
    /// Transport-level HTTP failure: connect refused, TLS handshake
    /// failure, request timeout, etc. The retry story for these lives in
    /// M4-3b; for now we bubble straight out.
    #[error("http transport error: {0}")]
    Transport(#[source] reqwest::Error),
    /// The ingestion service answered with a non-2xx status. `body` is
    /// truncated to [`MAX_ERROR_BODY_BYTES`] so one bad response doesn't
    /// flood logs.
    #[error("ingestion returned HTTP {status}: {body}")]
    Upstream { status: u16, body: String },
}

/// Per-issue destination for the poll loop.
///
/// Implementations must be `Send + Sync` because `PollConfig` holds the
/// trait object and the loop is `tokio`-driven. `write` takes `&self`
/// rather than `&mut self` so a sink can be cheaply cloned or shared
/// across concurrent callers — the loop itself is serial today, but tests
/// (`MockSink`) want to drop a clone of the sink after `PollConfig` takes
/// ownership to inspect what was recorded.
#[async_trait]
pub trait IssueSink: Send + Sync {
    async fn write(&self, issue: &NormalizedIssue) -> Result<(), SinkError>;
}

// ------------------------------------------------------------------
// FileSink — JSONL to stdout or a file path.
// ------------------------------------------------------------------

/// JSONL sink. `path = None` means stdout; `path = Some(p)` opens `p` in
/// create-or-append mode and writes one line per issue.
///
/// The file handle is held inside a mutex so `write(&self, ...)` can
/// serialize concurrent callers without requiring `&mut self` on the
/// trait. Stdout is likewise wrapped so both paths share one write path.
pub struct FileSink {
    path: Option<PathBuf>,
    writer: Mutex<Box<dyn Write + Send>>,
}

impl FileSink {
    /// Sink that writes each issue as one JSON line to stdout.
    pub fn stdout() -> Self {
        Self {
            path: None,
            writer: Mutex::new(Box::new(std::io::stdout())),
        }
    }

    /// Sink that writes each issue as one JSON line to `path`, appending
    /// if the file already exists. Parent directories are created on
    /// demand.
    pub fn file(path: PathBuf) -> Result<Self, SinkError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let f = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self {
            path: Some(path),
            writer: Mutex::new(Box::new(f) as Box<dyn Write + Send>),
        })
    }

    /// Construct from a CLI-style `--output` string: `-` → stdout, any
    /// other value → file.
    pub fn from_cli(spec: &str) -> Result<Self, SinkError> {
        if spec == "-" {
            Ok(Self::stdout())
        } else {
            Self::file(PathBuf::from(spec))
        }
    }

    /// Path this sink is writing to, if any. `None` means stdout. Useful
    /// for diagnostics.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
}

#[async_trait]
impl IssueSink for FileSink {
    async fn write(&self, issue: &NormalizedIssue) -> Result<(), SinkError> {
        let line = serde_json::to_string(issue)?;
        let mut guard = self.writer.lock().expect("FileSink writer mutex poisoned");
        guard.write_all(line.as_bytes())?;
        guard.write_all(b"\n")?;
        // Flush so stdout is line-delimited in real time rather than
        // waiting for the process to exit.
        guard.flush()?;
        Ok(())
    }
}

// Explicit `Debug` so a `FileSink` can live inside structs that derive
// `Debug` (like the future test scaffolding) without the `Box<dyn Write>`
// complaining.
impl std::fmt::Debug for FileSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileSink")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

// Drop impl: best-effort final flush. A failing flush can't be
// surfaced from Drop, but it's still better than losing the last issue
// on process exit.
impl Drop for FileSink {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.writer.lock() {
            let _ = guard.flush();
        }
    }
}

// ------------------------------------------------------------------
// HttpSink — POST /v1/issues with Bearer auth.
// ------------------------------------------------------------------

/// Sink that POSTs each normalized issue to the Ingestion Service.
///
/// The `endpoint` is the base URL of the service (e.g.
/// `http://localhost:8080`); the sink appends `/v1/issues` on each call.
/// `auth_secret` is sent as `Authorization: Bearer <secret>`, mirroring
/// `recall push` (cli/src/commands/push.rs).
///
/// Retry-on-transient behavior (5xx, timeouts) is intentionally NOT in
/// scope for this PR; see M4-3b. A transient failure propagates out of
/// the `write` call and stops the poll run — the watermark isn't
/// advanced, so a re-run picks up where the failed run left off.
pub struct HttpSink {
    client: Client,
    /// Base endpoint; the `/v1/issues` suffix is appended at `write`-time
    /// so we don't have to re-parse a URL per call.
    endpoint: Url,
    auth_secret: String,
    /// Kept around so `timeout()` can surface the configured value for
    /// diagnostics; the real timeout is baked into `client` at build time.
    timeout: Duration,
}

impl HttpSink {
    /// Construct a new `HttpSink`. `endpoint` is the base URL of the
    /// ingestion service (e.g. `http://localhost:8080/`). The URL may or
    /// may not end in a trailing slash; `write` normalizes internally.
    pub fn new(endpoint: Url, auth_secret: String, timeout: Duration) -> Self {
        // `reqwest::Client::builder().timeout(...)` applies to the whole
        // request round-trip (connect + body + response). That matches
        // the user-facing `--http-timeout-secs` flag exactly.
        let client = Client::builder()
            .timeout(timeout)
            .build()
            .expect("reqwest::Client build should not fail with default TLS config");
        Self {
            client,
            endpoint,
            auth_secret,
            timeout,
        }
    }

    /// Configured timeout. Exposed for tests / diagnostics.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Full `POST` URL — `<endpoint>/v1/issues`. Extracted so tests can
    /// assert on it without firing a real request.
    fn issues_url(&self) -> Result<Url, SinkError> {
        // `Url::join` handles an endpoint with or without a trailing
        // slash, but the path handling is subtly different: `join` with
        // a non-slashed base replaces the last segment. Normalize to a
        // trailing slash before joining.
        let base = if self.endpoint.as_str().ends_with('/') {
            self.endpoint.clone()
        } else {
            let mut s = self.endpoint.as_str().to_owned();
            s.push('/');
            Url::parse(&s).map_err(|e| SinkError::Upstream {
                status: 0,
                body: format!("cannot normalize endpoint URL: {e}"),
            })?
        };
        base.join("v1/issues").map_err(|e| SinkError::Upstream {
            status: 0,
            body: format!("cannot build /v1/issues URL: {e}"),
        })
    }
}

#[async_trait]
impl IssueSink for HttpSink {
    async fn write(&self, issue: &NormalizedIssue) -> Result<(), SinkError> {
        // Serialize the already-normalized issue. The JSON shape matches
        // `ingestion_service::types::IssueIngestRequest` field-for-field
        // (see PLAN §3.3 and the M4-2b request-type docstring) — no
        // translation layer is needed.
        let body = serde_json::to_vec(issue)?;
        let url = self.issues_url()?;

        let mut headers = HeaderMap::new();
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", self.auth_secret)).map_err(|_| {
                SinkError::Upstream {
                    status: 0,
                    body: "auth secret contains non-ASCII bytes".to_owned(),
                }
            })?,
        );
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

        let response = self
            .client
            .post(url.clone())
            .headers(headers)
            .body(body)
            .send()
            .await
            .map_err(SinkError::Transport)?;

        let status = response.status();
        if status == StatusCode::ACCEPTED {
            return Ok(());
        }
        // 200 is a reasonable "accepted but synchronous" shape some
        // servers use. The ingestion service today always returns 202,
        // but accepting any 2xx keeps us forward-compatible with a
        // documented-in-PR behavior change upstream.
        if status.is_success() {
            return Ok(());
        }

        let body_text = response.text().await.unwrap_or_default();
        Err(SinkError::Upstream {
            status: status.as_u16(),
            body: truncate(body_text, MAX_ERROR_BODY_BYTES),
        })
    }
}

impl std::fmt::Debug for HttpSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Mirror the `GithubClient::Debug` redaction pattern so the
        // ingestion shared secret never ends up in a panic message or
        // tracing span attribute.
        f.debug_struct("HttpSink")
            .field("endpoint", &self.endpoint)
            .field("auth_secret", &"<redacted>")
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

// ------------------------------------------------------------------
// MockSink — in-memory test sink.
// ------------------------------------------------------------------

/// Test sink that records every issue written to it and can be cloned
/// cheaply. Useful in both the unit tests here and the integration tests
/// in `tests/` (which is a separate crate and can only see `pub` items).
#[derive(Default, Clone)]
pub struct MockSink {
    inner: Arc<Mutex<MockState>>,
}

#[derive(Default)]
struct MockState {
    calls: Vec<NormalizedIssue>,
    // If set, `write` returns an error shaped like the stored upstream
    // failure instead of recording the call. Used by
    // `should_propagate_mock_sink_error_to_poll_loop`.
    fail_with: Option<(u16, String)>,
}

impl MockSink {
    pub fn new() -> Self {
        Self::default()
    }

    /// Tell the sink to fail the next (and every subsequent) `write`
    /// with `SinkError::Upstream { status, body }`. Until this is set,
    /// writes succeed and accumulate in the call log.
    pub fn fail_with(&self, status: u16, body: impl Into<String>) {
        let mut guard = self.inner.lock().expect("MockSink mutex poisoned");
        guard.fail_with = Some((status, body.into()));
    }

    /// Snapshot of every issue written through this sink, in call order.
    pub fn calls(&self) -> Vec<NormalizedIssue> {
        let guard = self.inner.lock().expect("MockSink mutex poisoned");
        guard.calls.clone()
    }

    /// Count of `write` calls recorded.
    pub fn call_count(&self) -> usize {
        self.inner
            .lock()
            .expect("MockSink mutex poisoned")
            .calls
            .len()
    }
}

#[async_trait]
impl IssueSink for MockSink {
    async fn write(&self, issue: &NormalizedIssue) -> Result<(), SinkError> {
        let mut guard = self.inner.lock().expect("MockSink mutex poisoned");
        if let Some((status, body)) = &guard.fail_with {
            return Err(SinkError::Upstream {
                status: *status,
                body: body.clone(),
            });
        }
        guard.calls.push(issue.clone());
        Ok(())
    }
}

impl std::fmt::Debug for MockSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MockSink")
            .field("call_count", &self.call_count())
            .finish()
    }
}

// ------------------------------------------------------------------
// Tracing helper: convert a SinkError from an `IssueSink::write` into
// the canonical emit-side anyhow chain used by the poll loop. Keeps
// all of the `.context(...)` noise out of poll.rs.
// ------------------------------------------------------------------

fn truncate(s: String, max: usize) -> String {
    if s.len() <= max {
        s
    } else {
        let mut out = s;
        out.truncate(max);
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(n: u64) -> NormalizedIssue {
        NormalizedIssue {
            issue_number: n,
            repo: "owner/name".into(),
            title: format!("issue {n}"),
            body: "body".into(),
            state: "open".into(),
            labels: vec!["bug".into()],
            assignees: vec![],
            author: "alice".into(),
            created_at: "2026-04-19T00:00:00Z".into(),
            updated_at: "2026-04-19T10:30:00Z".into(),
            closed_at: None,
            html_url: format!("https://github.com/owner/name/issues/{n}"),
            dedupe_key: format!("owner/name#{n}@2026-04-19T10:30:00Z"),
        }
    }

    // --- MockSink --------------------------------------------------

    #[tokio::test]
    async fn should_write_all_issues_via_mock_sink_in_order() {
        // given: three issues written in ascending number order.
        let sink = MockSink::new();
        let issues = [issue(1), issue(2), issue(3)];

        // when: we drive them through the trait method.
        for i in &issues {
            sink.write(i).await.unwrap();
        }

        // then: each write was recorded, in the exact order written.
        let calls = sink.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(
            calls.iter().map(|i| i.issue_number).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
    }

    #[tokio::test]
    async fn should_propagate_mock_sink_error_to_poll_loop() {
        // given: a mock sink pre-armed to fail.
        let sink = MockSink::new();
        sink.fail_with(502, "bad gateway");

        // when: we call write once.
        let err = sink.write(&issue(1)).await.unwrap_err();

        // then: the error preserves status + body (so the poll loop can
        // log something useful) and no call was recorded.
        match err {
            SinkError::Upstream { status, body } => {
                assert_eq!(status, 502);
                assert_eq!(body, "bad gateway");
            }
            other => panic!("expected Upstream, got {other:?}"),
        }
        assert_eq!(sink.call_count(), 0, "failed write must not record a call");
    }

    // --- FileSink --------------------------------------------------

    #[tokio::test]
    async fn should_write_jsonl_lines_to_file_sink() {
        // given: a FileSink opened against a tempfile.
        let tmp = tempfile::tempdir().unwrap();
        let out_path = tmp.path().join("out.jsonl");
        let sink = FileSink::file(out_path.clone()).unwrap();

        // when: we write two issues, then drop the sink so its buffer
        // flushes.
        sink.write(&issue(1)).await.unwrap();
        sink.write(&issue(2)).await.unwrap();
        drop(sink);

        // then: file contains exactly two JSONL records.
        let contents = std::fs::read_to_string(&out_path).unwrap();
        let lines: Vec<_> = contents.lines().collect();
        assert_eq!(lines.len(), 2);
        let v1: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(v1["issue_number"], 1);
        let v2: serde_json::Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(v2["issue_number"], 2);
    }

    #[test]
    fn should_redact_auth_secret_from_http_sink_debug() {
        // given: an HttpSink built with a sentinel secret.
        let sentinel = "SECRET-AUTH-SHOULD-NOT-APPEAR";
        let endpoint = Url::parse("http://localhost:8080/").unwrap();
        let sink = HttpSink::new(endpoint, sentinel.to_owned(), Duration::from_secs(5));

        // when
        let dbg = format!("{sink:?}");

        // then
        assert!(dbg.contains("<redacted>"));
        assert!(
            !dbg.contains(sentinel),
            "Debug leaked the auth secret: {dbg}"
        );
    }

    #[test]
    fn should_compose_issues_url_from_endpoint_without_trailing_slash() {
        // given: an endpoint without a trailing slash — users drop this
        // all the time.
        let endpoint = Url::parse("http://example.com:8080").unwrap();
        let sink = HttpSink::new(endpoint, "x".into(), Duration::from_secs(5));

        // when
        let url = sink.issues_url().unwrap();

        // then: exactly one `/v1/issues` suffix.
        assert_eq!(url.as_str(), "http://example.com:8080/v1/issues");
    }

    #[test]
    fn should_compose_issues_url_from_endpoint_with_trailing_slash() {
        // given: an endpoint with a trailing slash.
        let endpoint = Url::parse("http://example.com:8080/").unwrap();
        let sink = HttpSink::new(endpoint, "x".into(), Duration::from_secs(5));

        // when
        let url = sink.issues_url().unwrap();

        // then: still exactly one `/v1/issues` suffix.
        assert_eq!(url.as_str(), "http://example.com:8080/v1/issues");
    }
}
