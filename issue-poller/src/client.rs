//! Minimal GitHub REST API client for the issue poller.
//!
//! Only the endpoints we need are modeled: `GET /repos/{owner}/{name}/issues`
//! paginated with `since` / `page` / `per_page`. Anything else belongs in a
//! future client crate; this one is deliberately small so it can be vendored
//! in a single binary without pulling in `octocrab` or similar.
//!
//! The client respects `X-RateLimit-Remaining` / `X-RateLimit-Reset` and
//! sleeps when close to exhaustion so that a naive poll loop doesn't burn
//! through the hourly quota.

use std::fmt;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, USER_AGENT};
use reqwest::{Method, StatusCode, Url};
use serde_json::Value;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

const DEFAULT_USER_AGENT: &str = "recall-issue-poller/0.1";
const GITHUB_ACCEPT: &str = "application/vnd.github+json";
const RATE_LIMIT_THRESHOLD: u32 = 10;
const MAX_ERROR_BODY_BYTES: usize = 2048;

/// Thin, reqwest-backed GitHub REST client.
///
/// Constructed once per poll run. `http` is cheap to clone (it's an `Arc`
/// internally) but we don't share it across runs — the whole point of the
/// poller is that each invocation is a fresh process.
///
/// `Debug` is implemented manually so the GitHub token never leaks into log
/// output (tracing spans, panic messages, test diff prints). Mirrors the
/// pattern `query-service`'s `AuthState` uses; reviewer tick-004 flagged the
/// prior auto-derived `Debug` as a non-blocking post-merge follow-up.
#[derive(Clone)]
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub struct GithubClient {
    http: reqwest::Client,
    token: String,
    base: Url,
}

impl fmt::Debug for GithubClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GithubClient")
            .field("http", &self.http)
            .field("base", &self.base)
            .field("token", &"<redacted>")
            .finish()
    }
}

impl GithubClient {
    /// Build a client that talks to `https://api.github.com/`.
    pub fn new(token: String) -> Result<Self, ClientError> {
        Self::with_base(
            token,
            Url::parse("https://api.github.com/").expect("static URL parses"),
        )
    }

    /// Build a client pointed at an arbitrary `base` URL — used by tests to
    /// aim at a `wiremock` mock server. `base` must be parseable as a URL
    /// and typically ends with a trailing `/`.
    pub fn with_base(token: String, base: Url) -> Result<Self, ClientError> {
        let http = reqwest::Client::builder()
            .user_agent(DEFAULT_USER_AGENT)
            .build()
            .map_err(ClientError::Build)?;
        Ok(Self { http, token, base })
    }

    /// Fetch a single page of issues for `repo` (`owner/name`).
    ///
    /// - `since`: if `Some`, only return issues with `updated_at >= since`.
    /// - `page`: 1-based page number.
    /// - `per_page`: up to 100 per GitHub's hard cap.
    ///
    /// On `404`, returns [`ClientError::NotFound`]. On `401` / `403`, returns
    /// [`ClientError::Unauthorized`]. On any other non-2xx, returns
    /// [`ClientError::Upstream`] with a body truncated to 2 KiB.
    pub async fn list_issues_page(
        &self,
        repo: &str,
        since: Option<OffsetDateTime>,
        page: u32,
        per_page: u32,
    ) -> Result<Vec<Value>, ClientError> {
        let path = format!("repos/{repo}/issues");
        // `base` is validated at construction and `repo` is a
        // structurally-checked `owner/name` slug, so join errors are caller
        // bugs — we surface them with a clear message rather than wrapping
        // in one of the network-flavored variants.
        let mut url = self
            .base
            .join(&path)
            .map_err(|e| ClientError::BuildUrl(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("state", "all")
            .append_pair("sort", "updated")
            .append_pair("direction", "asc")
            .append_pair("page", &page.to_string())
            .append_pair("per_page", &per_page.to_string());
        if let Some(ts) = since {
            let formatted = ts.format(&Rfc3339).map_err(|_| ClientError::InvalidSince)?;
            url.query_pairs_mut().append_pair("since", &formatted);
        }

        let headers = self.default_headers()?;

        tracing::debug!(%url, "GET");

        let resp = self
            .http
            .request(Method::GET, url.clone())
            .headers(headers)
            .send()
            .await
            .map_err(ClientError::Request)?;

        let status = resp.status();
        let rate = RateLimit::from_headers(resp.headers());

        if status == StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound {
                repo: repo.to_owned(),
            });
        }
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(ClientError::Unauthorized);
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ClientError::Upstream {
                status: status.as_u16(),
                body: truncate(body, MAX_ERROR_BODY_BYTES),
            });
        }

        let body: Vec<Value> = resp.json().await.map_err(ClientError::Decode)?;

        if let Some(r) = rate {
            if r.remaining < RATE_LIMIT_THRESHOLD {
                let sleep_for = sleep_until(r.reset);
                tracing::info!(
                    remaining = r.remaining,
                    reset_epoch = r.reset,
                    sleep_secs = sleep_for.as_secs(),
                    "github rate limit low, sleeping until reset"
                );
                tokio::time::sleep(sleep_for).await;
            }
        }

        Ok(body)
    }

    fn default_headers(&self) -> Result<HeaderMap, ClientError> {
        let mut h = HeaderMap::new();
        h.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", self.token))
                .map_err(|_| ClientError::InvalidToken)?,
        );
        h.insert(ACCEPT, HeaderValue::from_static(GITHUB_ACCEPT));
        h.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_USER_AGENT));
        Ok(h)
    }
}

/// Errors produced by [`GithubClient::list_issues_page`].
///
/// Kept flat rather than nested because every variant maps one-to-one to a
/// caller-visible failure mode — there's nothing to collapse.
#[derive(Debug, thiserror::Error)]
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub enum ClientError {
    #[error("failed to build reqwest client: {0}")]
    Build(#[source] reqwest::Error),
    #[error("failed to build request URL: {0}")]
    BuildUrl(String),
    #[error("request failed: {0}")]
    Request(#[source] reqwest::Error),
    #[error("failed to decode response JSON: {0}")]
    Decode(#[source] reqwest::Error),
    #[error("repo not found: {repo}")]
    NotFound { repo: String },
    #[error("unauthorized (401/403) — check GITHUB_TOKEN")]
    Unauthorized,
    #[error("upstream returned HTTP {status}: {body}")]
    Upstream { status: u16, body: String },
    #[error("token contains non-ASCII characters; cannot build Authorization header")]
    InvalidToken,
    #[error("since timestamp could not be formatted as RFC-3339")]
    InvalidSince,
}

struct RateLimit {
    remaining: u32,
    /// Epoch seconds at which the rate limit window resets.
    reset: i64,
}

impl RateLimit {
    fn from_headers(h: &HeaderMap) -> Option<Self> {
        let remaining = h
            .get("x-ratelimit-remaining")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u32>().ok())?;
        let reset = h
            .get("x-ratelimit-reset")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<i64>().ok())?;
        Some(Self { remaining, reset })
    }
}

fn sleep_until(reset_epoch: i64) -> Duration {
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let delta = reset_epoch.saturating_sub(now).max(0);
    // Cap at 1 hour — a larger delta almost certainly means the header was
    // wrong / parsed with a bogus clock, and we'd rather retry soon than wedge.
    let secs = u64::try_from(delta).unwrap_or(0).min(3600);
    Duration::from_secs(secs)
}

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
    use serde_json::json;
    use wiremock::matchers::{header, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn client_for(server: &MockServer) -> GithubClient {
        let base = Url::parse(&format!("{}/", server.uri())).unwrap();
        GithubClient::with_base("ghp_test_token".to_owned(), base).unwrap()
    }

    fn issue(n: u64) -> Value {
        json!({
            "number": n,
            "title": format!("issue {n}"),
            "body": null,
            "state": "open",
            "user": { "login": "alice" },
            "labels": [],
            "assignees": [],
            "created_at": "2026-04-19T00:00:00Z",
            "updated_at": "2026-04-19T00:00:00Z",
            "closed_at": null,
            "html_url": format!("https://github.com/owner/name/issues/{n}")
        })
    }

    #[tokio::test]
    async fn should_page_through_multiple_pages_until_empty() {
        // given: page=1 returns two issues, page=2 returns empty
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/owner/name/issues"))
            .and(query_param("page", "1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(vec![issue(1), issue(2)]))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/repos/owner/name/issues"))
            .and(query_param("page", "2"))
            .respond_with(ResponseTemplate::new(200).set_body_json(Vec::<Value>::new()))
            .mount(&server)
            .await;
        let c = client_for(&server);

        // when
        let p1 = c
            .list_issues_page("owner/name", None, 1, 100)
            .await
            .unwrap();
        let p2 = c
            .list_issues_page("owner/name", None, 2, 100)
            .await
            .unwrap();

        // then
        assert_eq!(p1.len(), 2);
        assert!(p2.is_empty());
    }

    #[tokio::test]
    async fn should_return_not_found_on_404() {
        // given
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/owner/name/issues"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        let c = client_for(&server);

        // when
        let err = c
            .list_issues_page("owner/name", None, 1, 100)
            .await
            .unwrap_err();

        // then
        assert!(matches!(err, ClientError::NotFound { .. }));
    }

    #[tokio::test]
    async fn should_return_unauthorized_on_401() {
        // given
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/owner/name/issues"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&server)
            .await;
        let c = client_for(&server);

        // when
        let err = c
            .list_issues_page("owner/name", None, 1, 100)
            .await
            .unwrap_err();

        // then
        assert!(matches!(err, ClientError::Unauthorized));
    }

    #[tokio::test]
    async fn should_return_upstream_on_500() {
        // given
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/owner/name/issues"))
            .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
            .mount(&server)
            .await;
        let c = client_for(&server);

        // when
        let err = c
            .list_issues_page("owner/name", None, 1, 100)
            .await
            .unwrap_err();

        // then
        match err {
            ClientError::Upstream { status, body } => {
                assert_eq!(status, 500);
                assert_eq!(body, "boom");
            }
            other => panic!("expected Upstream, got {other:?}"),
        }
    }

    #[test]
    fn should_redact_token_from_debug_output() {
        // given: a client built with a sentinel token that must never appear
        // in `{:?}` output.
        let sentinel = "SECRET-TOKEN-THAT-MUST-NOT-APPEAR";
        let base = Url::parse("https://api.github.com/").unwrap();
        let c = GithubClient::with_base(sentinel.to_owned(), base).unwrap();

        // when
        let dbg = format!("{c:?}");

        // then
        assert!(
            dbg.contains("<redacted>"),
            "expected Debug output to contain `<redacted>`, got: {dbg}"
        );
        assert!(
            !dbg.contains(sentinel),
            "Debug output leaked the sentinel token: {dbg}"
        );
    }

    #[tokio::test]
    async fn should_include_bearer_token_in_requests() {
        // given: the mock only matches if the Authorization header is exact.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/owner/name/issues"))
            .and(header("authorization", "Bearer ghp_test_token"))
            .and(header("user-agent", DEFAULT_USER_AGENT))
            .and(header("accept", GITHUB_ACCEPT))
            .respond_with(ResponseTemplate::new(200).set_body_json(Vec::<Value>::new()))
            .mount(&server)
            .await;
        let c = client_for(&server);

        // when
        let out = c
            .list_issues_page("owner/name", None, 1, 100)
            .await
            .unwrap();

        // then
        assert!(out.is_empty());
    }
}
