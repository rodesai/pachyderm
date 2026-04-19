use anyhow::Context;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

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

    let app = query_service::router_with_state(query_service::AuthState::new(secret));
    axum::serve(listener, app).await.context("axum::serve")?;
    Ok(())
}
