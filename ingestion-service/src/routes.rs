use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

use crate::types::IssueIngestRequest;

pub async fn healthz() -> &'static str {
    "ok"
}

pub async fn sessions_stub() -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(json!({ "status": "not_implemented", "task": "M1-3" })),
    )
}

/// `POST /v1/issues` stub.
///
/// Validates the typed request shape, then returns 501. The real
/// `Ingestor::ingest` wiring lands in M4-2b once M1-3 unblocks.
pub async fn issues_stub(Json(req): Json<IssueIngestRequest>) -> impl IntoResponse {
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
        issue_number = req.issue_number,
        "issues stub hit — M4-2b not yet implemented"
    );

    (
        StatusCode::NOT_IMPLEMENTED,
        Json(json!({ "status": "not_implemented", "task": "M4-2b" })),
    )
        .into_response()
}
