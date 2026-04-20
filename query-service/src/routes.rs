use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

use crate::semantic::run_semantic_branch;
use crate::types::{ContextRequest, ContextResponse};
use crate::AppState;

pub async fn healthz() -> &'static str {
    "ok"
}

/// `POST /v1/context`.
///
/// Validates the request shape, runs the semantic retrieval branch, and
/// returns the results verbatim. The commit branch (M3-3) and the merge /
/// rerank / excerpt-decoration step (M3-4) land in follow-up PRs; until
/// then `results` is populated purely from raw vector hits with
/// `reason = "vector"`.
pub async fn post_context(
    State(state): State<AppState>,
    Json(req): Json<ContextRequest>,
) -> impl IntoResponse {
    if let Err(err) = req.validate() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "invalid_request",
                "reason": err.to_string(),
            })),
        )
            .into_response();
    }

    let results = match run_semantic_branch(&*state.embedder, &*state.vector_client, &req).await {
        Ok(hits) => hits,
        Err(e) => {
            // Don't leak the underlying error message to clients — it
            // may contain endpoint URLs or similar. `tracing::error!`
            // captures the detail server-side for debugging.
            tracing::error!(error = %e, repo = %req.repo, "semantic branch failed");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "internal_error" })),
            )
                .into_response();
        }
    };

    tracing::info!(
        repo = %req.repo,
        k = req.k,
        commit_shas = req.commit_shas.len(),
        include_issues = req.include_issues,
        hit_count = results.len(),
        "context served (semantic-only; commit branch lands in M3-3)"
    );

    Json(ContextResponse { results }).into_response()
}
