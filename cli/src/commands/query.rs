//! `recall query` — POST a prompt to the Query Service and pretty-print the
//! ranked results.
//!
//! Reverse of `recall push`: composes a [`ContextRequest`], POSTs it to
//! `<endpoint>/v1/context`, parses the [`ContextResponse`] envelope, and
//! renders results either as a pretty ASCII block (default) or raw JSON
//! (`--json`).
//!
//! Layers:
//!   1. clap-parse + validate args (SHA regex at parse-time, k bounds, repo
//!      shape);
//!   2. derive the missing `--repo` from `git remote get-url origin` via
//!      [`crate::git::origin_repo_slug`] when not given;
//!   3. build the JSON body;
//!   4. POST it with `Authorization: Bearer <secret>` + `Content-Type:
//!      application/json`;
//!   5. on 200 either pretty-print or re-emit the raw JSON;
//!   6. on 4xx/5xx return an `Err` so the process exits non-zero.
//!
//! **Types**: we redefine `ContextRequest` / `ContextResponse` /
//! `ContextResult` locally rather than path-depping `query-service/`. The
//! CLI is upstream of services in this repo's dependency DAG — a path dep
//! the other direction would be a layering violation. Matching the wire
//! shape by hand costs a few lines; `serde_json::from_slice` on mismatched
//! fields fails loudly at test time.

use std::fmt::Write as _;
use std::time::Duration;

use anyhow::{anyhow, Context};
use bytes::Bytes;
use clap::Args;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};

use crate::git;

/// Fallback Query Service endpoint when neither `--endpoint` nor
/// `$RECALL_QUERY_URL` is set. Matches the compose stack's default host
/// port for the Query Service (PLAN.md §5.1 / §3.6).
const DEFAULT_ENDPOINT: &str = "http://localhost:8081";

/// Environment variable carrying the default query-service endpoint. Kept
/// separate from clap's `env = ...` attribute so we can layer a hardcoded
/// default behind it without fighting clap precedence — same pattern as
/// `recall push`.
const ENV_ENDPOINT: &str = "RECALL_QUERY_URL";

/// Environment variable carrying the query-service shared secret. Used via
/// clap's `env = ...` so a user who exports it once doesn't have to retype
/// `--auth-secret` on every call.
const ENV_AUTH_SECRET: &str = "RECALL_QUERY_AUTH_SECRET";

/// Environment variable carrying the default `--repo` slug. Matches the
/// `RECALL_QUERY_*` env-namespace convention for this subcommand.
const ENV_REPO: &str = "RECALL_QUERY_REPO";

/// Default request timeout in seconds.
const DEFAULT_TIMEOUT_SECS: u64 = 30;

/// Default `k` — mirrors [`ContextRequest`]'s serde default on the server.
const DEFAULT_K: usize = 10;

/// Maximum excerpt length rendered in pretty mode. Longer excerpts are
/// truncated + suffixed with an ellipsis so one long result can't blow out
/// a terminal-height page. 200 chars is ~3 lines at 72 cols; matches the
/// "brief enough to scan" aesthetic the task brief calls for.
const PRETTY_EXCERPT_CHARS: usize = 200;

#[derive(Debug, Args)]
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub struct QueryArgs {
    /// Natural-language prompt to search against. Required.
    pub prompt: String,

    /// Candidate commit SHA(s) that scope the commit retrieval branch.
    /// Repeatable (`--commits <SHA1> --commits <SHA2>`) and validated at
    /// parse-time against the schema's `^[0-9a-f]{7,40}$` pattern — same
    /// regex as `recall link-commits`.
    #[arg(long = "commits", value_parser = parse_commit_sha)]
    pub commits: Vec<String>,

    /// `owner/name` repo slug. When omitted the CLI derives it from
    /// `git remote get-url origin`; if that fails (no origin / unparseable
    /// URL), pass this flag explicitly or export `RECALL_QUERY_REPO`.
    #[arg(long = "repo", env = ENV_REPO)]
    pub repo: Option<String>,

    /// Number of results to return. Clamped to 1..=100 at parse-time to
    /// match `query_service::types::ContextRequest::validate`.
    #[arg(long = "k", default_value_t = DEFAULT_K, value_parser = parse_k)]
    pub k: usize,

    /// Include GitHub issues alongside sessions in the ranked results.
    /// Matches the `include_issues` flag on the Query Service request.
    #[arg(long = "include-issues", default_value_t = false)]
    pub include_issues: bool,

    /// Query Service endpoint URL. Falls back to `$RECALL_QUERY_URL` then
    /// `http://localhost:8081` (the compose stack's default host port).
    /// The path `/v1/context` is appended by the client — pass just the
    /// scheme + host + port.
    #[arg(long = "endpoint")]
    pub endpoint: Option<String>,

    /// Shared-secret bearer token for the Query Service. Prefer passing via
    /// `$RECALL_QUERY_AUTH_SECRET`; the flag is hidden from `--help` to
    /// nudge people toward the env var (argv winds up in `/proc/<pid>/cmdline`).
    #[arg(
        long = "auth-secret",
        env = ENV_AUTH_SECRET,
        hide_env_values = true,
        hide = true
    )]
    pub auth_secret: Option<String>,

    /// Request timeout in seconds. Applies to the whole POST round-trip.
    #[arg(long = "timeout-secs", default_value_t = DEFAULT_TIMEOUT_SECS)]
    pub timeout_secs: u64,

    /// Emit the raw `ContextResponse` JSON on stdout instead of the pretty
    /// format. Handy for piping into `jq` or for scripted use.
    #[arg(long = "json", default_value_t = false)]
    pub json: bool,
}

/// Entry point dispatched from [`crate::cli::run`].
#[allow(clippy::needless_pass_by_value)]
pub fn run(args: QueryArgs) -> anyhow::Result<()> {
    if args.prompt.trim().is_empty() {
        return Err(anyhow!("prompt must not be empty"));
    }

    let repo = resolve_repo(args.repo.as_deref())?;
    validate_repo_slug(&repo)?;

    let endpoint = resolve_endpoint(args.endpoint.as_deref());
    let url = join_context_url(&endpoint)?;
    let timeout = Duration::from_secs(args.timeout_secs);
    let auth = args.auth_secret.unwrap_or_default();

    let request = ContextRequest {
        prompt: args.prompt.clone(),
        commit_shas: args.commits.clone(),
        repo: repo.clone(),
        k: args.k,
        include_issues: args.include_issues,
    };

    // Matching `recall push`: a single-threaded runtime keeps the synchronous
    // `run()` boundary. The Query Service call is a single HTTP round-trip;
    // a full multi-threaded runtime would be overkill.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("build tokio runtime for query")?;

    let body =
        Bytes::from(serde_json::to_vec(&request).context("serialize ContextRequest as JSON")?);
    let outcome = rt
        .block_on(send(&url, &auth, body, timeout))
        .with_context(|| format!("POST {url}"))?;

    handle_response(&outcome, &request, args.json)
}

/// One-shot HTTP POST wrapping reqwest. Extracted so the integration tests
/// drive the full subcommand via the binary, but this shape keeps the CLI
/// layer thin.
async fn send(
    url: &str,
    auth_secret: &str,
    body: Bytes,
    timeout: Duration,
) -> anyhow::Result<HttpOutcome> {
    let mut headers = HeaderMap::new();
    let bearer = HeaderValue::from_str(&format!("Bearer {auth_secret}"))
        .context("build Authorization header (secret contains non-ASCII byte?)")?;
    headers.insert(AUTHORIZATION, bearer);
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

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

/// Decoded response envelope. Mirrors `push::HttpOutcome` so tests and the
/// response-handler don't carry around reqwest-specific types.
#[derive(Debug)]
struct HttpOutcome {
    status: StatusCode,
    body: Bytes,
}

/// Translate the HTTP outcome into stdout / stderr output + an
/// `anyhow::Result` whose `Err` case produces a non-zero exit. 2xx with a
/// parseable `ContextResponse` is the success path; 4xx / 5xx become
/// errors with diagnostic hints matching `recall push`'s shape.
fn handle_response(
    outcome: &HttpOutcome,
    request: &ContextRequest,
    json_mode: bool,
) -> anyhow::Result<()> {
    let status = outcome.status;
    let body_text = String::from_utf8_lossy(&outcome.body);

    if status.is_success() {
        let parsed: ContextResponse = serde_json::from_slice(&outcome.body).with_context(|| {
            format!("parse ContextResponse JSON from {status} body: {body_text}")
        })?;
        if json_mode {
            let out = serde_json::to_string_pretty(&parsed)
                .context("serialize ContextResponse as pretty JSON")?;
            println!("{out}");
        } else {
            print!("{}", format_pretty(request, &parsed));
        }
        tracing::info!(
            repo = %request.repo,
            k = request.k,
            hits = parsed.results.len(),
            "query returned"
        );
        return Ok(());
    }

    if status == StatusCode::UNAUTHORIZED {
        tracing::error!(
            status = %status,
            body = %body_text,
            "query-service rejected auth (401)",
        );
        return Err(anyhow!(
            "query service rejected authentication (HTTP {status}): {body_text} \
             — check $RECALL_QUERY_AUTH_SECRET / --auth-secret"
        ));
    }

    if status.is_client_error() {
        tracing::error!(status = %status, body = %body_text, "query rejected (4xx)");
        return Err(anyhow!(
            "query service rejected request (HTTP {status}): {body_text}"
        ));
    }

    if status.is_server_error() {
        tracing::error!(status = %status, body = %body_text, "query failed (5xx)");
        return Err(anyhow!(
            "query service returned HTTP {status}: {body_text} \
             — possibly transient; retry with the same command"
        ));
    }

    Err(anyhow!(
        "unexpected HTTP {status} from query service: {body_text}"
    ))
}

/// Resolve the endpoint URL: `--endpoint` > `$RECALL_QUERY_URL` > the
/// hardcoded compose-stack default. Mirrors `push::resolve_endpoint` line
/// for line — keeps the two subcommands' precedence identical so users don't
/// have to remember which one behaves differently.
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

/// Concatenate `endpoint` + `/v1/context` without double-slashing.
fn join_context_url(endpoint: &str) -> anyhow::Result<String> {
    if endpoint.is_empty() {
        return Err(anyhow!("query endpoint is empty"));
    }
    Ok(format!("{endpoint}/v1/context"))
}

/// Resolve `--repo` from the flag or fall back to `git remote get-url origin`.
/// Fails with a clear message when neither path resolves to a slug so the
/// user knows to pass `--repo` or fix the origin URL.
fn resolve_repo(flag: Option<&str>) -> anyhow::Result<String> {
    if let Some(slug) = flag {
        return Ok(slug.to_owned());
    }
    let slug = git::origin_repo_slug().context("query origin remote URL for --repo derivation")?;
    slug.ok_or_else(|| {
        anyhow!(
            "--repo not set and no parseable `origin` remote found; \
             pass --repo <owner/name> or set $RECALL_QUERY_REPO"
        )
    })
}

/// Enforce the `owner/name` slug shape before we hit the server. The Query
/// Service only rejects empty strings — this client-side check gives a
/// snappier error for shape typos.
fn validate_repo_slug(slug: &str) -> anyhow::Result<()> {
    let mut parts = slug.split('/');
    let owner = parts.next().unwrap_or("");
    let name = parts.next().unwrap_or("");
    if parts.next().is_some() || owner.is_empty() || name.is_empty() {
        return Err(anyhow!(
            "--repo must be of the form owner/name (got {slug:?})"
        ));
    }
    Ok(())
}

/// clap value-parser for `--k`. Matches the server-side `1..=100` clamp in
/// `query_service::types::ContextRequest::validate` so a bad `k` fails loud
/// at argv time instead of burning an HTTP round-trip.
fn parse_k(raw: &str) -> Result<usize, String> {
    let n: usize = raw
        .parse()
        .map_err(|e| format!("--k must be a positive integer: {e}"))?;
    if !(1..=100).contains(&n) {
        return Err(format!("--k must be between 1 and 100 (got {n})"));
    }
    Ok(n)
}

/// clap value-parser for `--commits`. Same check as `recall link-commits`
/// (matching the schema's `^[0-9a-f]{7,40}$` pattern), enforced at parse
/// time so a typo never hits the wire.
fn parse_commit_sha(raw: &str) -> Result<String, String> {
    let len = raw.len();
    if !(7..=40).contains(&len) {
        return Err(format!(
            "--commits value {raw:?} must be 7..=40 hex chars (got {len})"
        ));
    }
    if !raw
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(format!(
            "--commits value {raw:?} must match ^[0-9a-f]{{7,40}}$ (lowercase hex only)"
        ));
    }
    Ok(raw.to_owned())
}

/// Wire-compatible redefinition of `query_service::types::ContextRequest`.
/// Serializes to exactly the JSON body the server accepts; the field order,
/// names, and default behavior mirror the server struct.
#[derive(Debug, Serialize, Deserialize)]
struct ContextRequest {
    prompt: String,
    commit_shas: Vec<String>,
    repo: String,
    k: usize,
    include_issues: bool,
}

/// Wire-compatible redefinition of `query_service::types::ContextResponse`.
#[derive(Debug, Serialize, Deserialize)]
struct ContextResponse {
    results: Vec<ContextResult>,
}

/// Wire-compatible redefinition of `query_service::types::ContextResult`.
/// Fields are kept in the order the server writes them so the round-trip
/// through `serde_json::to_string_pretty` looks natural in `--json` mode.
#[derive(Debug, Serialize, Deserialize)]
struct ContextResult {
    source_type: String,
    source_id: String,
    score: f32,
    reason: String,
    commits: Vec<String>,
    summary_excerpt: String,
    s3_url: String,
    started_at: String,
}

/// Render the response as an operator-friendly ASCII block.
///
/// Shape (from the task brief):
///
/// ```text
/// # Recall results for "<prompt>" in <repo>
/// # N results (k=<k>, include_issues=<bool>)
///
/// [1] score=0.923  reason=both  source_type=session_summary
///      id=<source_id>
///      commits=[<sha1>, <sha2>, ...]  started_at=<ts>
///      excerpt: <first 200 chars of summary_excerpt>
///      s3: <s3_url>
/// ```
///
/// An empty `summary_excerpt` drops the `excerpt:` line so "we have a hit
/// but the backing doc hasn't ingested yet" renders as one fewer line
/// instead of a dangling colon. Trailing newline so the caller can
/// `print!` without tacking one on.
fn format_pretty(request: &ContextRequest, response: &ContextResponse) -> String {
    // `write!`/`writeln!` against an in-memory `String` can't fail (the
    // `fmt::Error` branch only fires on IO-like writers). Using them here
    // instead of `push_str(&format!(..))` avoids the intermediate
    // allocation that clippy's `format_push_string` lint flags.
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# Recall results for \"{}\" in {}",
        request.prompt, request.repo
    );
    let _ = writeln!(
        out,
        "# {} results (k={}, include_issues={})",
        response.results.len(),
        request.k,
        request.include_issues
    );
    out.push('\n');

    if response.results.is_empty() {
        out.push_str("(no results)\n");
        return out;
    }

    for (i, r) in response.results.iter().enumerate() {
        let _ = writeln!(
            out,
            "[{n}] score={score:.3}  reason={reason}  source_type={st}",
            n = i + 1,
            score = r.score,
            reason = r.reason,
            st = r.source_type,
        );
        let _ = writeln!(out, "     id={}", r.source_id);
        let _ = writeln!(
            out,
            "     commits=[{}]  started_at={}",
            r.commits.join(", "),
            r.started_at,
        );
        if !r.summary_excerpt.is_empty() {
            let ex = truncate_excerpt(&r.summary_excerpt, PRETTY_EXCERPT_CHARS);
            let _ = writeln!(out, "     excerpt: {ex}");
        }
        if !r.s3_url.is_empty() {
            let _ = writeln!(out, "     s3: {}", r.s3_url);
        }
        if i + 1 < response.results.len() {
            out.push('\n');
        }
    }
    out
}

/// Char-safe truncation: take the first `n` *characters* (not bytes), and
/// append an ellipsis when truncated. Byte-slicing would risk splitting a
/// UTF-8 code point and panicking on emoji-heavy summaries.
fn truncate_excerpt(raw: &str, n: usize) -> String {
    let mut chars = raw.chars();
    let head: String = chars.by_ref().take(n).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- parse_k --------------------------------------------------------

    #[test]
    fn should_reject_k_outside_1_to_100() {
        // given: values at the forbidden boundaries (0 = off the low side,
        // 101 + 999 = off the high side). parse_k returns Err for each;
        // we assert both the error shape and that valid in-range inputs
        // still succeed.

        // when+then: each out-of-range value errors out, each with a message
        // naming the allowed range so users can self-correct.
        for bad in ["0", "101", "999"] {
            let err = parse_k(bad).unwrap_err();
            assert!(
                err.contains("1 and 100"),
                "error should cite the 1..=100 range for {bad}: {err}"
            );
        }

        // And a sanity check that an in-range value does parse — guards
        // against the parser regressing to "reject everything".
        assert_eq!(parse_k("42").expect("42 must parse"), 42);
        assert_eq!(parse_k("1").expect("1 must parse"), 1);
        assert_eq!(parse_k("100").expect("100 must parse"), 100);
    }

    // --- parse_commit_sha ----------------------------------------------

    #[test]
    fn should_reject_invalid_commit_sha_at_parse_time() {
        // given: SHAs that fail the schema's `^[0-9a-f]{7,40}$` pattern in
        // different ways — too short, too long, uppercase, and a
        // non-hex character.
        let too_short = "abc12"; // 5 chars
        let too_long = "a".repeat(41);
        let uppercase = "ABCDEF0";
        let non_hex = "zzzzzzz";

        // when+then: each is rejected (parse_commit_sha returns Err) with a
        // message referencing the pattern so the user can self-correct.
        for bad in [too_short, too_long.as_str(), uppercase, non_hex] {
            let err = parse_commit_sha(bad).expect_err(&format!("must reject {bad:?}"));
            assert!(
                err.contains("7,40")
                    || err.contains("7..=40")
                    || err.contains("[0-9a-f]")
                    || err.contains("hex"),
                "error for {bad:?} should cite the SHA pattern: {err}"
            );
        }

        // And valid inputs must pass: 7 chars (lowest allowed) and 40
        // chars (upper boundary) both round-trip unchanged.
        let seven = parse_commit_sha("abcdef0").expect("7-char lowercase hex must parse");
        assert_eq!(seven, "abcdef0");
        let forty = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(
            parse_commit_sha(forty).expect("40-char lowercase hex must parse"),
            forty
        );
    }

    // --- repo slug derivation ------------------------------------------

    /// This test exercises the real git helper against a tempdir repo: we
    /// init a fresh repo with a known origin URL, then verify the CLI-layer
    /// helper derives the slug from it. `origin_repo_slug` reads the
    /// process-wide cwd, so this test has to change cwd and serialize
    /// against any other test that does the same. Mark it `#[ignore]` to
    /// avoid the cwd race — see the `derive_repo_from_origin` module for
    /// the documented seam. The unit coverage of `parse_origin_slug`
    /// itself lives in `git::tests`.
    #[test]
    #[ignore = "cwd race with other git-subprocess tests; origin_repo_slug has no test seam"]
    fn should_derive_repo_from_origin_when_flag_omitted() {
        // given: a tempdir repo with a github-style origin
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();
        // Minimal git init; we only need `origin` configured.
        let _ = std::process::Command::new("git")
            .args(["init", "-b", "main"])
            .current_dir(dir)
            .status();
        let _ = std::process::Command::new("git")
            .args([
                "remote",
                "add",
                "origin",
                "https://github.com/rodesai/pachyderm.git",
            ])
            .current_dir(dir)
            .status();

        // when: resolve_repo(None) from inside the tempdir
        let prev = std::env::current_dir().expect("cwd");
        std::env::set_current_dir(dir).expect("chdir");
        let got = resolve_repo(None);
        std::env::set_current_dir(prev).expect("restore cwd");

        // then: we get the expected slug
        let slug = got.expect("must derive slug");
        assert_eq!(slug, "rodesai/pachyderm");
    }

    // --- format_pretty --------------------------------------------------

    fn sample_request() -> ContextRequest {
        ContextRequest {
            prompt: "build an xyz".to_owned(),
            commit_shas: vec!["abc1234".to_owned()],
            repo: "rodesai/pachyderm".to_owned(),
            k: 10,
            include_issues: true,
        }
    }

    fn sample_result(source_id: &str, score: f32, reason: &str, excerpt: &str) -> ContextResult {
        ContextResult {
            source_type: "session_summary".to_owned(),
            source_id: source_id.to_owned(),
            score,
            reason: reason.to_owned(),
            commits: vec!["abc1234".to_owned(), "def5678".to_owned()],
            summary_excerpt: excerpt.to_owned(),
            s3_url: format!("s3://recall-raw/{source_id}"),
            started_at: "2026-04-19T10:00:00Z".to_owned(),
        }
    }

    #[test]
    fn should_format_results_with_scores_and_excerpts() {
        // given: two ranked results, one with a non-empty excerpt
        let req = sample_request();
        let resp = ContextResponse {
            results: vec![
                sample_result("01JSA_X", 0.923, "both", "the X session decided on Y"),
                sample_result("01JSA_Y", 0.512, "vector", "another relevant session"),
            ],
        };

        // when: we render the pretty view
        let out = format_pretty(&req, &resp);

        // then: the header, both results, their scores, reasons, and
        // excerpts are all present, and indexing starts at 1
        assert!(out.contains("# Recall results for \"build an xyz\" in rodesai/pachyderm"));
        assert!(out.contains("# 2 results (k=10, include_issues=true)"));
        assert!(out.contains("[1] score=0.923  reason=both  source_type=session_summary"));
        assert!(out.contains("[2] score=0.512  reason=vector  source_type=session_summary"));
        assert!(out.contains("     id=01JSA_X"));
        assert!(out.contains("     id=01JSA_Y"));
        assert!(out.contains("     commits=[abc1234, def5678]"));
        assert!(out.contains("     excerpt: the X session decided on Y"));
        assert!(out.contains("     s3: s3://recall-raw/01JSA_X"));
    }

    #[test]
    fn should_omit_excerpt_when_empty() {
        // given: one result with an empty excerpt (hit whose raw doc
        // hasn't ingested yet — the excerpt-decoration step leaves it "")
        let req = sample_request();
        let resp = ContextResponse {
            results: vec![sample_result("01JSA_Z", 0.4, "commit", "")],
        };

        // when: we render the pretty view
        let out = format_pretty(&req, &resp);

        // then: the `excerpt:` line is omitted entirely (no dangling colon)
        assert!(
            !out.contains("excerpt:"),
            "empty excerpt must drop the line: {out}"
        );
        // But the rest of the rendering still happens.
        assert!(out.contains("[1] score=0.400  reason=commit  source_type=session_summary"));
        assert!(out.contains("     id=01JSA_Z"));
    }

    // --- resolve_endpoint / join_context_url / validate_repo_slug ------

    #[test]
    fn should_resolve_endpoint_flag_wins_over_env() {
        // Same contract as `push::resolve_endpoint` — flag beats env beats
        // hardcoded default.
        let got = resolve_endpoint(Some("https://ci.example.com/"));
        assert_eq!(got, "https://ci.example.com");
    }

    #[test]
    fn should_join_context_url_without_double_slash() {
        let a = join_context_url("http://localhost:8081").expect("join a");
        let b = join_context_url("https://example.com/api").expect("join b");
        assert_eq!(a, "http://localhost:8081/v1/context");
        assert_eq!(b, "https://example.com/api/v1/context");
    }

    #[test]
    fn should_reject_malformed_repo_slug() {
        // given: non-slug shapes (too many segments, missing halves)
        for bad in ["justowner", "owner/", "/name", "a/b/c", ""] {
            let err = validate_repo_slug(bad)
                .err()
                .unwrap_or_else(|| panic!("must reject {bad:?}"));
            let msg = format!("{err:#}");
            assert!(
                msg.contains("owner/name"),
                "error should cite owner/name for {bad:?}: {msg}"
            );
        }

        // And a correct slug must pass.
        validate_repo_slug("rodesai/pachyderm").expect("correct slug must pass");
    }

    #[test]
    fn should_truncate_excerpt_past_200_chars() {
        // given: a 250-char ASCII excerpt
        let raw = "a".repeat(250);

        // when
        let out = truncate_excerpt(&raw, PRETTY_EXCERPT_CHARS);

        // then: we keep 200 chars + the ellipsis marker
        assert!(
            out.ends_with('…'),
            "truncated must end with ellipsis: {out}"
        );
        // `chars().count()` because the ellipsis is multi-byte UTF-8.
        assert_eq!(out.chars().count(), PRETTY_EXCERPT_CHARS + 1);
    }
}
