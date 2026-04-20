//! Query service — axum scaffolding for the Recall query API.
//!
//! M3-1 delivered the router wiring, auth middleware, request/response
//! types, and a stub `POST /v1/context` handler. M3-2 (this crate) wires
//! the semantic-retrieval branch: the handler now embeds the prompt,
//! hits `opendata-vector`'s search endpoint with a repo + source-type
//! filter, and returns each raw hit as a `ContextResult` with
//! `reason = "vector"`. The merge / rerank / excerpt decoration step
//! lands in M3-4; the commit branch lands in M3-3.
//!
//! See `PLAN.md` section 3.6 for the endpoint contract.

use std::sync::Arc;

use axum::middleware;
use axum::routing::{get, post};
use axum::Router;
use tower_http::trace::TraceLayer;

pub mod auth;
pub mod routes;
pub mod semantic;
pub mod types;
pub mod vector_search;

pub use auth::AuthState;
pub use vector_search::{
    HttpVectorSearchClient, MockVectorSearchClient, SearchError, SearchFilter, SearchHit,
    VectorSearchClient,
};

use recall_embed::Embedder;

/// Combined application state shared across routes.
///
/// Lives on `axum::extract::State<AppState>` — chosen over per-dep extractors
/// because every `/v1/*` route will eventually need auth + embedder +
/// vector search + (M3-3+) the `SoR` client. Bundling them reduces handler
/// signatures and lets tests construct a single state value that mirrors
/// production.
#[derive(Clone)]
pub struct AppState {
    pub auth: AuthState,
    pub embedder: Arc<dyn Embedder>,
    pub vector_client: Arc<dyn VectorSearchClient>,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("auth", &self.auth)
            .field("embedder", &"<dyn Embedder>")
            .field("vector_client", &"<dyn VectorSearchClient>")
            .finish()
    }
}

impl AppState {
    /// Build an [`AppState`] from the three component Arcs. Keeps the
    /// field layout internal so tests / main can add future components
    /// without breaking existing call sites.
    pub fn new(
        auth: AuthState,
        embedder: Arc<dyn Embedder>,
        vector_client: Arc<dyn VectorSearchClient>,
    ) -> Self {
        Self {
            auth,
            embedder,
            vector_client,
        }
    }
}

/// Build a router with an explicit [`AppState`].
///
/// The binary entrypoint reads configuration from the process env and
/// constructs the state itself; tests build the router directly with a
/// hand-wired `AppState` (mock embedder, mock vector client) so they never
/// touch env.
pub fn router_with_state(state: AppState) -> Router {
    // Protected `/v1/*` routes. We split the protected router so the auth
    // middleware cleanly wraps only those routes and does not touch `/healthz`.
    let protected = Router::new()
        .route("/v1/context", post(routes::post_context))
        .route_layer(middleware::from_fn_with_state(
            state.auth.clone(),
            auth::require_bearer,
        ))
        .with_state(state);

    Router::new()
        .route("/healthz", get(routes::healthz))
        .merge(protected)
        .layer(TraceLayer::new_for_http())
}
