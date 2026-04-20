//! Query service — axum scaffolding for the Recall query API.
//!
//! M3-1 delivered the router wiring, auth middleware, request/response
//! types, and a stub `POST /v1/context` handler. M3-2 wired the
//! semantic-retrieval branch (embed → vector search → `reason = "vector"`).
//! M3-3 wired the commit-retrieval branch: the handler queries the
//! `commit_to_sessions` DDB GSI for the request's `commit_shas`, enriches
//! each hit from the base table, and returns one
//! [`ContextResult`](crate::types::ContextResult) per match with
//! `reason = "commit"`. M3-4 (this crate) replaces the placeholder
//! concat+truncate with the real merge step from PLAN §3.6:
//! `source_id` union, `max(semantic, commit) + 0.1` bonus when both
//! branches contributed, sort by score desc, truncate to `k`, then decorate
//! each surviving result with an excerpt fetched in parallel from the
//! consumer's `recall-raw` S3 bucket.
//!
//! See `PLAN.md` section 3.6 for the endpoint contract.

use std::sync::Arc;

use axum::middleware;
use axum::routing::{get, post};
use axum::Router;
use tower_http::trace::TraceLayer;

pub mod auth;
pub mod commit_branch;
pub mod ddb_client;
pub mod merge;
pub mod routes;
pub mod s3_client;
pub mod semantic;
pub mod types;
pub mod vector_search;

pub use auth::AuthState;
pub use ddb_client::{
    DdbError, DdbSessionsClient, HttpDdbClient, MockDdbSessionsClient, SessionMatch,
};
pub use merge::merge_branches;
pub use s3_client::{
    ExcerptError, HttpS3ExcerptClient, MockS3ExcerptClient, S3ExcerptClient, EXCERPT_MAX_CHARS,
};
pub use vector_search::{
    HttpVectorSearchClient, MockVectorSearchClient, SearchError, SearchFilter, SearchHit,
    VectorSearchClient,
};

use recall_embed::Embedder;

/// Combined application state shared across routes.
///
/// Lives on `axum::extract::State<AppState>` — chosen over per-dep extractors
/// because every `/v1/*` route needs auth + embedder + vector search + the
/// DDB client + the S3 excerpt client. Bundling them reduces handler
/// signatures and lets tests construct a single state value that mirrors
/// production.
#[derive(Clone)]
pub struct AppState {
    pub auth: AuthState,
    pub embedder: Arc<dyn Embedder>,
    pub vector_client: Arc<dyn VectorSearchClient>,
    pub ddb_client: Arc<dyn DdbSessionsClient>,
    pub s3_client: Arc<dyn S3ExcerptClient>,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("auth", &self.auth)
            .field("embedder", &"<dyn Embedder>")
            .field("vector_client", &"<dyn VectorSearchClient>")
            .field("ddb_client", &"<dyn DdbSessionsClient>")
            .field("s3_client", &"<dyn S3ExcerptClient>")
            .finish()
    }
}

impl AppState {
    /// Build an [`AppState`] from the component Arcs. Keeps the field
    /// layout internal so tests / main can add future components without
    /// breaking existing call sites.
    pub fn new(
        auth: AuthState,
        embedder: Arc<dyn Embedder>,
        vector_client: Arc<dyn VectorSearchClient>,
        ddb_client: Arc<dyn DdbSessionsClient>,
        s3_client: Arc<dyn S3ExcerptClient>,
    ) -> Self {
        Self {
            auth,
            embedder,
            vector_client,
            ddb_client,
            s3_client,
        }
    }
}

/// Build a router with an explicit [`AppState`].
///
/// The binary entrypoint reads configuration from the process env and
/// constructs the state itself; tests build the router directly with a
/// hand-wired `AppState` (mock embedder, mock vector client, mock DDB) so
/// they never touch env.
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
