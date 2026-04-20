use std::sync::Arc;

use anyhow::Context;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

use query_service::{
    AppState, AuthState, HttpDdbClient, HttpS3ExcerptClient, HttpS3RawClient,
    HttpVectorSearchClient,
};
use recall_embed::MockEmbedder;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    // Fail fast if the secret is not configured.
    let secret = std::env::var("RECALL_QUERY_AUTH_SECRET")
        .context("RECALL_QUERY_AUTH_SECRET must be set")?;

    // Default 8081 — ingestion-service owns 8080; these two services run side
    // by side in the compose stack.
    let port: u16 = std::env::var("RECALL_QUERY_PORT")
        .ok()
        .map(|s| s.parse())
        .transpose()
        .context("RECALL_QUERY_PORT must be a valid u16")?
        .unwrap_or(8081);

    let addr = format!("0.0.0.0:{port}");
    let listener = TcpListener::bind(&addr)
        .await
        .with_context(|| format!("bind {addr}"))?;
    tracing::info!(%addr, "query-service listening");

    // Phase 1: MockEmbedder only — real providers (Voyage/Claude) wire in
    // via Secrets Manager during Phase 2 (see PLAN.md §6 / D2). Dimension
    // 1024 matches voyage-3-large so the upstream vector-DB schema stays
    // consistent between phases.
    let embedder = Arc::new(MockEmbedder::default_1024());
    let vector_client =
        Arc::new(HttpVectorSearchClient::from_env().context("build vector search client")?);
    // M3-3: DDB client for the commit branch. Reads RECALL_DDB_ENDPOINT /
    // RECALL_DDB_SESSIONS_TABLE from env, aligning with consumer/src/writer.rs.
    let ddb_client = Arc::new(
        HttpDdbClient::from_env()
            .await
            .context("build ddb sessions client")?,
    );
    // M3-4 / M3-5: two S3 clients against the same bucket — excerpt-shaped
    // decoration for the context merge, and raw-bytes streaming for the
    // secondary detail endpoints. Same env vars
    // (RECALL_S3_ENDPOINT / RECALL_S3_BUCKET_RAW) as consumer's `Writer`.
    let s3_client = Arc::new(
        HttpS3ExcerptClient::from_env()
            .await
            .context("build s3 excerpt client")?,
    );
    let s3_raw_client = Arc::new(
        HttpS3RawClient::from_env()
            .await
            .context("build s3 raw client")?,
    );
    let state = AppState::new(
        AuthState::new(secret),
        embedder,
        vector_client,
        ddb_client,
        s3_client,
        s3_raw_client,
    );

    let app = query_service::router_with_state(state);
    axum::serve(listener, app).await.context("axum::serve")?;
    Ok(())
}
