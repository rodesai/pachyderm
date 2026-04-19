use axum::middleware;
use axum::routing::{get, post};
use axum::Router;
use tower_http::trace::TraceLayer;

pub mod auth;
pub mod routes;
pub mod types;

/// Build a router using the shared secret from `RECALL_INGESTION_AUTH_SECRET`.
///
/// Panics if the env var is unset — the binary entrypoint is expected to call
/// this only after verifying the process is configured. Tests use
/// [`router_with_state`] to inject the secret explicitly.
pub fn router() -> Router {
    let secret = std::env::var("RECALL_INGESTION_AUTH_SECRET")
        .expect("RECALL_INGESTION_AUTH_SECRET must be set");
    router_with_state(auth::AuthState::new(secret))
}

/// Build a router with an explicit [`auth::AuthState`] — primarily for tests.
pub fn router_with_state(state: auth::AuthState) -> Router {
    // Protected `/v1/*` routes. We split the protected router so the auth
    // middleware cleanly wraps only those routes and does not touch `/healthz`.
    let protected = Router::new()
        .route("/v1/sessions", post(routes::sessions_stub))
        .route("/v1/issues", post(routes::issues_stub))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_bearer,
        ))
        .with_state(state);

    Router::new()
        .route("/healthz", get(routes::healthz))
        .merge(protected)
        .layer(TraceLayer::new_for_http())
}
