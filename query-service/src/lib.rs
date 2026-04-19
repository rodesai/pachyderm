//! Query service skeleton — axum scaffolding for the Recall query API.
//!
//! Scope of this crate at M3-1: router wiring, auth middleware, request/response
//! types, and a stub `POST /v1/context` handler that returns empty results. The
//! real semantic + commit branches land in M3-2..M3-5. See `PLAN.md` section 3.6
//! for the endpoint contract.

use axum::middleware;
use axum::routing::{get, post};
use axum::Router;
use tower_http::trace::TraceLayer;

pub mod auth;
pub mod routes;
pub mod types;

pub use auth::AuthState;

/// Build a router with an explicit [`AuthState`].
///
/// The binary entrypoint reads the secret from the process env and constructs
/// the state itself; tests build the router directly so they never touch env.
pub fn router_with_state(state: AuthState) -> Router {
    // Protected `/v1/*` routes. We split the protected router so the auth
    // middleware cleanly wraps only those routes and does not touch `/healthz`.
    let protected = Router::new()
        .route("/v1/context", post(routes::context_stub))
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
