use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

pub async fn healthz() -> &'static str {
    "ok"
}

pub async fn sessions_stub() -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(json!({ "status": "not_implemented", "task": "M1-3" })),
    )
}
