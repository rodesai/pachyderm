//! `GET /v1/issues/{repo_owner}/{repo_name}/{issue_number}` —
//! secondary detail endpoint for normalized GitHub issues.
//!
//! Per PLAN §3.6 "Secondary endpoints", this returns the normalized
//! issue JSON the Consumer would have written to `recall-raw`.
//!
//! # Status: scaffold only
//!
//! The issues ingestion path is future work. PLAN §3.5 specifies a
//! `recall_issues` DDB table with PK `repo#issue_number` and an
//! `s3_key` attribute, and §3.3 specifies a canonical normalized issue
//! JSON. However, the Consumer as of M1-5..M3-3 does NOT write this
//! table. The issue poller (`issue-poller/`) produces normalized JSON
//! lines but no code path wires those into the ingestion service +
//! consumer + DDB writer. This is a future gap that lands in a later
//! milestone (M4-2b ingestion handler + consumer issues writer).
//!
//! Ship the endpoint scaffold anyway: the route + handler + trait
//! methods + tests form a seam that a future PR can light up by:
//! 1. Making the Consumer write `recall_issues` rows.
//! 2. Replacing [`crate::DdbSessionsClient::get_issue_by_repo_and_number`]'s
//!    `Ok(None)` stub with a real `GetItem` against the issues table.
//! 3. The handler and tests here work as-is against that implementation.
//!
//! Until then, production requests always get `404 not_found`. Tests
//! exercise the seeded-mock path to lock in the response shape.
//!
//! # Route shape
//!
//! `GET /v1/issues/{owner}/{name}/{number}` — three path segments because
//! GitHub repo slugs are `owner/name`. Axum's Path extractor does not
//! tolerate `/` inside a single path segment, so we accept the owner
//! and name as separate segments and recombine to `{owner}/{name}` for
//! the DDB lookup.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use crate::s3_raw_client::S3Error;
use crate::AppState;

/// Handler for `GET /v1/issues/{owner}/{name}/{number}`.
///
/// Returns:
/// - `400` — `owner` or `name` empty, or `number` parsed to 0.
/// - `404` — no DDB row for `(owner/name, number)` (current default)
///   OR DDB row exists but the S3 object is missing.
/// - `500` — DDB or S3 error.
/// - `200` — JSON body of the normalized issue document.
pub async fn get_issue(
    Path((owner, name, issue_number)): Path<(String, String, u64)>,
    State(state): State<AppState>,
) -> Response {
    // Step 1 — validate path params. `issue_number` comes through typed
    // as u64 so a non-numeric value short-circuits in axum's extractor
    // with a 400 of its own. `issue_number = 0` is nonsensical (GitHub
    // issue numbers start at 1); reject it explicitly.
    if owner.trim().is_empty() || name.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "invalid_repo",
                "reason": "repo owner and name must both be non-empty",
            })),
        )
            .into_response();
    }
    // Reject path traversal / obvious malformed slugs.
    for segment in [&owner, &name] {
        if segment.contains('/') || segment.contains("..") {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "error": "invalid_repo",
                    "reason": "repo segments must not contain '/' or '..'",
                })),
            )
                .into_response();
        }
    }
    if issue_number == 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "invalid_issue_number",
                "reason": "issue_number must be >= 1",
            })),
        )
            .into_response();
    }

    let repo = format!("{owner}/{name}");

    // Step 2 — DDB lookup. Under the current codebase this always
    // returns `Ok(None)` — the issues table isn't populated yet (see
    // module docs). Tests exercise the Some(...) path via the mock.
    let detail = match state
        .ddb_client
        .get_issue_by_repo_and_number(&repo, issue_number)
        .await
    {
        Ok(Some(d)) => d,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({
                    "error": "not_found",
                    "reason": "no issue with that (repo, number)",
                })),
            )
                .into_response();
        }
        Err(e) => {
            tracing::error!(error = %e, repo = %repo, issue_number = issue_number, "ddb get_issue failed");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "internal_error" })),
            )
                .into_response();
        }
    };

    // Step 3 — S3 fetch by the explicit `s3_key` stored on the DDB row
    // (PLAN §3.5: `s3_key` attribute on `recall_issues`).
    match state.s3_raw_client.fetch_raw_by_key(&detail.s3_key).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(bytes))
            .expect("build response"),
        Err(S3Error::NotFound { .. }) => {
            tracing::info!(
                repo = %repo,
                issue_number = issue_number,
                s3_key = %detail.s3_key,
                "issue DDB row present but S3 object missing"
            );
            (
                StatusCode::NOT_FOUND,
                Json(json!({
                    "error": "not_found",
                    "reason": "issue document not available",
                })),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, repo = %repo, issue_number = issue_number, "s3 fetch failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "internal_error" })),
            )
                .into_response()
        }
    }
}
