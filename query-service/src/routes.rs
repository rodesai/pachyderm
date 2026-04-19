use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

use crate::types::{ContextRequest, ContextResponse};

pub async fn healthz() -> &'static str {
    "ok"
}

/// `POST /v1/context` stub.
///
/// Validates the request shape, then returns an empty `results` vec. The real
/// semantic + commit branches and the merge/rerank step land in M3-2..M3-5.
pub async fn context_stub(Json(req): Json<ContextRequest>) -> impl IntoResponse {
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

    tracing::info!(
        repo = %req.repo,
        k = req.k,
        commit_shas = req.commit_shas.len(),
        include_issues = req.include_issues,
        "context stub hit — M3-2+ not yet implemented"
    );

    Json(ContextResponse { results: vec![] }).into_response()
}
