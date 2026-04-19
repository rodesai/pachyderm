use axum::extract::{Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use subtle::ConstantTimeEq;

/// Shared state carrying the expected bearer secret.
///
/// Chose `State` over `Extension` here: it gives compile-time typing at the
/// handler boundary and lets the test harness build the router with an
/// explicit secret without touching process env.
#[derive(Clone, Debug)]
#[allow(clippy::module_name_repetitions)]
pub struct AuthState {
    secret: String,
}

impl AuthState {
    #[must_use]
    pub fn new(secret: impl Into<String>) -> Self {
        Self {
            secret: secret.into(),
        }
    }

    fn matches(&self, presented: &str) -> bool {
        self.secret.as_bytes().ct_eq(presented.as_bytes()).into()
    }
}

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({ "error": "unauthorized" })),
    )
        .into_response()
}

/// Axum middleware that enforces `Authorization: Bearer <secret>`.
pub async fn require_bearer(State(state): State<AuthState>, req: Request, next: Next) -> Response {
    let Some(header_value) = req.headers().get(header::AUTHORIZATION) else {
        return unauthorized();
    };
    let Ok(header_str) = header_value.to_str() else {
        return unauthorized();
    };
    let Some(token) = header_str.strip_prefix("Bearer ") else {
        return unauthorized();
    };

    if !state.matches(token) {
        return unauthorized();
    }

    next.run(req).await
}
