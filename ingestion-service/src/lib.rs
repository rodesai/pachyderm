use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::middleware;
use axum::routing::{get, post};
use axum::Router;
use tower_http::trace::TraceLayer;

pub mod auth;
pub mod ingestor;
pub mod issues;
pub mod opendata_ingestor;
pub mod routes;
pub mod sessions;
pub mod types;

use crate::ingestor::RecallIngestor;
use crate::opendata_ingestor::OpendataIngestor;
use crate::sessions::IngestorState;
use crate::types::MAX_SESSION_TARBALL_BYTES;

/// Axum's default body-extractor limit is 2 MiB — far below
/// [`MAX_SESSION_TARBALL_BYTES`]. We raise the limit slightly above the
/// handler's cap so the `SessionIngestRequest::validate` path is the one
/// rejecting over-cap requests (and returning a helpful JSON body),
/// rather than axum short-circuiting with a bare 413. The extra
/// 4 KiB of slack lets the 64-MiB-plus-one test case reach the handler.
const AXUM_BODY_LIMIT: usize = MAX_SESSION_TARBALL_BYTES + 4 * 1024;

/// Build a router using the shared secret from `RECALL_INGESTION_AUTH_SECRET`,
/// the default repo slug from `RECALL_INGESTION_REPO_DEFAULT`, and the
/// ingest bucket from `RECALL_S3_BUCKET_INGEST`. Wires [`OpendataIngestor`]
/// as the production `RecallIngestor` impl (backed by MinIO/S3 through
/// upstream `AmazonS3Builder::from_env()`).
///
/// Panics if a mandatory env var is unset or the upstream ingestor fails
/// to construct — the binary entrypoint is expected to call this only
/// after verifying the process is configured. Tests use [`router_with_state`]
/// to inject both states explicitly (and typically drive a `MockIngestor`).
pub fn router() -> Router {
    let secret = std::env::var("RECALL_INGESTION_AUTH_SECRET")
        .expect("RECALL_INGESTION_AUTH_SECRET must be set");
    let repo_default = std::env::var("RECALL_INGESTION_REPO_DEFAULT")
        .expect("RECALL_INGESTION_REPO_DEFAULT must be set");
    let bucket = std::env::var("RECALL_S3_BUCKET_INGEST")
        .expect("RECALL_S3_BUCKET_INGEST must be set (e.g. `recall-ingest` in compose)");

    let auth = auth::AuthState::new(secret);
    let ingestor: Arc<dyn RecallIngestor> = Arc::new(
        OpendataIngestor::new(&bucket, repo_default.clone()).expect("OpendataIngestor init failed"),
    );
    router_with_state(IngestorState::new(auth, ingestor, repo_default))
}

/// Build a router with an explicit [`IngestorState`] — primarily for tests.
pub fn router_with_state(state: IngestorState) -> Router {
    // The auth middleware needs an `AuthState`; the handlers need an
    // `IngestorState`. We clone `AuthState` out of the bundle and pass
    // it to `from_fn_with_state` so the middleware is fully decoupled
    // from the ingestor wiring.
    let auth = state.auth.clone();

    // Protected `/v1/*` routes. Split so the auth middleware cleanly
    // wraps only those routes and does not touch `/healthz`.
    //
    // `DefaultBodyLimit::max` on `/v1/sessions` raises axum's built-in
    // 2-MiB cap so the handler-level size check in `ingest_session`
    // (which returns a structured 413 JSON body) is the one doing the
    // rejection, not axum's silent cut-off.
    let protected = Router::new()
        .route(
            "/v1/sessions",
            post(sessions::ingest_session).layer(DefaultBodyLimit::max(AXUM_BODY_LIMIT)),
        )
        .route("/v1/issues", post(issues::post_issues))
        .route_layer(middleware::from_fn_with_state(auth, auth::require_bearer))
        .with_state(state);

    Router::new()
        .route("/healthz", get(routes::healthz))
        .merge(protected)
        .layer(TraceLayer::new_for_http())
}
