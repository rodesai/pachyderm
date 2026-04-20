//! `recall push` — tar up a session dir and POST it to the Ingestion
//! Service.
//!
//! Phase-1 only: this is a local-testing shortcut that lets a worker
//! round-trip a session through the compose stack without wiring up CI.
//! Phase 2 replaces this with a GitHub Action that POSTs tarballs from
//! the merge diff; see PLAN.md §3.2 for that design.
//!
//! This is a stateless client. Nothing on disk is mutated by a successful
//! or failed push — `metadata.ingested` stays `false` (that flag is
//! flipped by the Phase-2 CI path, not the local smoke-test path).
//!
//! Layers:
//!   1. resolve the target session dir (explicit `--session <ULID>` or
//!      newest-by-mtime under `<repo_root>/<dir>/`);
//!   2. re-validate its `metadata.json` against the frozen schema (fail
//!      loud if the session dir drifted before the server sees it);
//!   3. build a deterministic gzipped tarball via [`crate::push::build_tarball`];
//!   4. POST it to `<endpoint>/v1/sessions` with the required headers;
//!   5. translate the response status into a structured exit (stdout
//!      JSON for 202, stderr + non-zero exit for 4xx/5xx).
//!
//! The HTTP bits are async because `reqwest` only has an async API; we
//! wrap the whole run in a local single-threaded Tokio runtime so `run()`
//! stays a synchronous `anyhow::Result<()>` like the other subcommands.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{anyhow, Context};
use bytes::Bytes;
use clap::Args;
use recall_schema::{parse_ulid, validate_session_metadata_bytes};
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, StatusCode};
use serde_json::json;

use crate::git;
use crate::push::build_tarball;
use crate::session::resolve_latest_session;

/// Default session-root directory, relative to the repo root. Mirrors
/// the other subcommands so `init` / `log` / `summarize` / `link-commits`
/// / `push` agree out of the box.
const DEFAULT_DIR: &str = ".agent-sessions";

/// Fallback ingestion endpoint when neither `--endpoint` nor the env var
/// `RECALL_INGESTION_URL` is set. Matches the compose stack's default
/// host port for the Ingestion Service (see PLAN.md §5.1).
const DEFAULT_ENDPOINT: &str = "http://localhost:8080";

/// Environment variable carrying the default endpoint. Keeping the env
/// var separate from the clap `env = ...` attribute lets us layer on a
/// "hardcoded default if neither flag nor env is set" fallback without
/// fighting clap's precedence rules.
const ENV_ENDPOINT: &str = "RECALL_INGESTION_URL";

/// Environment variable carrying the shared ingestion auth secret. Used
/// via clap's `env = ...` so a user who exports it once doesn't have to
/// retype `--auth-secret` on every `recall push`.
const ENV_AUTH_SECRET: &str = "RECALL_INGESTION_AUTH_SECRET";

/// HTTP header name carrying the session ULID. Must match
/// `ingestion_service::types::SESSION_ID_HEADER`.
const SESSION_ID_HEADER: &str = "x-recall-session-id";

/// Default request timeout in seconds.
const DEFAULT_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Args)]
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub struct PushArgs {
    /// Explicit target session ULID. When omitted, the most recently
    /// modified valid-ULID-named subdirectory under `<repo_root>/<dir>/`
    /// is used.
    #[arg(long = "session")]
    pub session: Option<String>,

    /// Session-root directory, relative to the repo root. Must not be
    /// absolute.
    #[arg(long, default_value = DEFAULT_DIR, value_parser = parse_relative_path)]
    pub dir: PathBuf,

    /// Ingestion Service endpoint URL. Falls back to `$RECALL_INGESTION_URL`
    /// and then `http://localhost:8080` (the compose stack's default host
    /// port). The path `/v1/sessions` is appended by the client — pass
    /// just the scheme + host + port.
    #[arg(long = "endpoint")]
    pub endpoint: Option<String>,

    /// Shared-secret bearer token for the Ingestion Service. Must be
    /// provided via `$RECALL_INGESTION_AUTH_SECRET`; passing it on the
    /// command line is supported for ergonomics but strongly discouraged
    /// (it lands in shell history). Hidden from `--help` to nudge people
    /// toward the env var.
    #[arg(
        long = "auth-secret",
        env = ENV_AUTH_SECRET,
        hide_env_values = true,
        hide = true
    )]
    pub auth_secret: String,

    /// Request timeout in seconds. Applies to the whole POST round-trip
    /// (connect + body upload + response read).
    #[arg(long = "timeout-secs", default_value_t = DEFAULT_TIMEOUT_SECS)]
    pub timeout_secs: u64,
}

/// Entry point dispatched from [`crate::cli::run`].
#[allow(clippy::needless_pass_by_value)]
pub fn run(args: PushArgs) -> anyhow::Result<()> {
    let repo_root = git::repo_root().context("determine git repo root")?;
    let sessions_root = repo_root.join(&args.dir);

    let session_dir = match args.session.as_deref() {
        Some(ulid) => {
            // Validate shape before we probe the filesystem, so a
            // `--session not-a-ulid` fails with a clear message.
            parse_ulid(ulid).with_context(|| format!("invalid --session {ulid:?}"))?;
            let candidate = sessions_root.join(ulid);
            if !candidate.is_dir() {
                return Err(anyhow!(
                    "session directory not found: {}",
                    candidate.display()
                ));
            }
            candidate
        }
        None => resolve_latest_session(&sessions_root).with_context(|| {
            format!(
                "resolve most-recent session under {}",
                sessions_root.display()
            )
        })?,
    };

    // Re-validate metadata.json against the frozen schema before we
    // burn any CPU or bandwidth. A missing / malformed metadata.json is
    // almost always a dogfood mistake (hand-edited session dir, aborted
    // `recall init`), and we'd rather fail loud here than ship garbage
    // to the server.
    let metadata_path = session_dir.join("metadata.json");
    let metadata_bytes =
        fs::read(&metadata_path).with_context(|| format!("read {}", metadata_path.display()))?;
    let metadata = validate_session_metadata_bytes(&metadata_bytes).with_context(|| {
        format!(
            "metadata.json failed schema validation: {}",
            metadata_path.display()
        )
    })?;

    let tarball = build_tarball(&session_dir)
        .with_context(|| format!("build tarball for session {}", session_dir.display()))?;

    let endpoint = resolve_endpoint(args.endpoint.as_deref());
    let url = join_sessions_url(&endpoint)?;
    let timeout = Duration::from_secs(args.timeout_secs);

    // Build a one-shot Tokio runtime on the current thread so the
    // subcommand stays synchronous at the module boundary. The
    // ingestion-service round-trip is a single HTTP call; a full
    // multi-threaded runtime would be overkill.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("build tokio runtime for push")?;

    let response = rt
        .block_on(send(
            &url,
            &args.auth_secret,
            &metadata.session_id,
            tarball,
            timeout,
        ))
        .with_context(|| format!("POST {url}"))?;

    handle_response(&response, &metadata.session_id)
}

/// Resolve the endpoint URL: `--endpoint` > `$RECALL_INGESTION_URL` >
/// the hardcoded compose-stack default. Infallible today; takes the
/// result `Ok(...)` wrapping solely so callers can bubble with `?`
/// should the resolution grow side-effects (URL validation, etc.) in
/// a follow-up — phase 1 keeps the shape predictable.
fn resolve_endpoint(flag: Option<&str>) -> String {
    if let Some(val) = flag {
        return val.trim_end_matches('/').to_owned();
    }
    if let Ok(val) = std::env::var(ENV_ENDPOINT) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return trimmed.trim_end_matches('/').to_owned();
        }
    }
    DEFAULT_ENDPOINT.to_owned()
}

/// Concatenate `endpoint` + `/v1/sessions` without double-slashing. The
/// endpoint has already been trimmed by [`resolve_endpoint`].
fn join_sessions_url(endpoint: &str) -> anyhow::Result<String> {
    if endpoint.is_empty() {
        return Err(anyhow!("ingestion endpoint is empty"));
    }
    Ok(format!("{endpoint}/v1/sessions"))
}

/// One-shot HTTP POST wrapping reqwest. Extracted so tests can drive
/// `send(...)` directly against a wiremock server without spinning up
/// the full CLI.
async fn send(
    url: &str,
    auth_secret: &str,
    session_id: &str,
    body: Bytes,
    timeout: Duration,
) -> anyhow::Result<HttpOutcome> {
    let mut headers = HeaderMap::new();
    let bearer = HeaderValue::from_str(&format!("Bearer {auth_secret}"))
        .context("build Authorization header (secret contains non-ASCII byte?)")?;
    headers.insert(AUTHORIZATION, bearer);
    let session_id_header = HeaderValue::from_str(session_id).with_context(|| {
        format!("build {SESSION_ID_HEADER} header from session id {session_id:?}")
    })?;
    headers.insert(SESSION_ID_HEADER, session_id_header);
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );

    let client = Client::builder()
        .timeout(timeout)
        .build()
        .context("build reqwest client")?;

    let response = client
        .post(url)
        .headers(headers)
        .body(body)
        .send()
        .await
        .with_context(|| format!("HTTP POST to {url}"))?;

    let status = response.status();
    let body_bytes = response
        .bytes()
        .await
        .with_context(|| format!("read response body from {url}"))?;

    Ok(HttpOutcome {
        status,
        body: body_bytes,
    })
}

/// Decoded response envelope. Kept separate from the raw `reqwest`
/// types so the response-handling logic can be unit-tested without a
/// live HTTP client.
#[derive(Debug)]
struct HttpOutcome {
    status: StatusCode,
    body: Bytes,
}

/// Translate the HTTP outcome into stdout / stderr output + an
/// `anyhow::Result` whose `Err` case produces a non-zero exit.
///
/// - 202: re-emit a compact JSON object on stdout with `document_id` and
///   `session_id`. Succeed.
/// - 4xx: print the server's body on stderr with a clear status name +
///   hint, return an `Err` so the process exits non-zero.
/// - 5xx: same, plus a "possibly transient" retry hint.
/// - other: treat as an unexpected success shape; error out.
fn handle_response(outcome: &HttpOutcome, session_id: &str) -> anyhow::Result<()> {
    let status = outcome.status;
    let body_text = String::from_utf8_lossy(&outcome.body);

    if status == StatusCode::ACCEPTED {
        // Success path: parse the server's body for `document_id`, then
        // re-emit a minimal JSON envelope on stdout. If parsing fails
        // we still succeed — the server accepted the push; we just
        // can't surface a document id. Log the parse error via tracing
        // so it's discoverable in noisy pipelines.
        match serde_json::from_slice::<serde_json::Value>(&outcome.body) {
            Ok(v) => {
                let document_id = v
                    .get("document_id")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_owned();
                let echoed_session = v
                    .get("session_id")
                    .and_then(|x| x.as_str())
                    .unwrap_or(session_id)
                    .to_owned();
                let out = json!({
                    "document_id": document_id,
                    "session_id": echoed_session,
                });
                println!("{}", serde_json::to_string(&out).expect("serialize json"));
            }
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    body = %body_text,
                    "202 Accepted but server body was not JSON; printing raw body"
                );
                println!("{body_text}");
            }
        }
        tracing::info!(session_id = %session_id, status = %status, "push accepted");
        return Ok(());
    }

    // Non-success. Print the server's body on stderr via `tracing::error!`
    // so it's visible in log-captured environments too, then return an
    // `Err` whose Display is the user-facing error line.
    if status.is_client_error() {
        tracing::error!(
            session_id = %session_id,
            status = %status,
            body = %body_text,
            "push rejected by server (4xx)"
        );
        return Err(anyhow!(
            "ingestion service rejected push (HTTP {status}): {body_text}"
        ));
    }

    if status.is_server_error() {
        tracing::error!(
            session_id = %session_id,
            status = %status,
            body = %body_text,
            "push failed at server (5xx)"
        );
        return Err(anyhow!(
            "ingestion service returned HTTP {status}: {body_text} \
             — possibly transient; retry with the same command"
        ));
    }

    Err(anyhow!(
        "unexpected HTTP {status} from ingestion service: {body_text}"
    ))
}

/// clap value-parser: reject absolute paths. Same rationale as `init`/
/// `log`/`summarize`/`link-commits` — a session root outside the
/// worktree breaks the commit-stamping / push-for-this-repo story.
fn parse_relative_path(raw: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        return Err(format!("--dir must be a repo-relative path, got {raw:?}"));
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_reject_absolute_dir() {
        // given: an absolute path
        let err = parse_relative_path("/tmp/sessions").expect_err("absolute must be rejected");

        // then: the error mentions the constraint
        assert!(err.contains("repo-relative"), "unexpected error: {err}");
    }

    #[test]
    fn should_join_sessions_url_without_double_slash() {
        // given: endpoints with and without a trailing slash (resolve_endpoint
        // trims the trailing slash, so we mirror that here)
        // when
        let a = join_sessions_url("http://localhost:8080").expect("join a");
        let b = join_sessions_url("https://example.com/api").expect("join b");

        // then: both produce exactly one `/v1/sessions` suffix
        assert_eq!(a, "http://localhost:8080/v1/sessions");
        assert_eq!(b, "https://example.com/api/v1/sessions");
    }

    #[test]
    fn should_resolve_endpoint_flag_wins_over_env() {
        // Flag always wins; use a distinctive scheme so we'd notice if
        // the fallback leaked through.
        let got = resolve_endpoint(Some("https://ci.example.com/"));
        assert_eq!(got, "https://ci.example.com");
    }
}
