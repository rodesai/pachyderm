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

    // Fail fast if mandatory env is not configured. `router()` panics on
    // the same vars — this is a nicer, contextual error path for operators.
    std::env::var("RECALL_INGESTION_AUTH_SECRET")
        .context("RECALL_INGESTION_AUTH_SECRET must be set")?;
    std::env::var("RECALL_INGESTION_REPO_DEFAULT")
        .context("RECALL_INGESTION_REPO_DEFAULT must be set (e.g. `rodesai/pachyderm`)")?;
    let bucket = std::env::var("RECALL_S3_BUCKET_INGEST")
        .context("RECALL_S3_BUCKET_INGEST must be set (e.g. `recall-ingest` in compose)")?;

    let port: u16 = std::env::var("RECALL_INGESTION_PORT")
        .ok()
        .map(|s| s.parse())
        .transpose()
        .context("RECALL_INGESTION_PORT must be a valid u16")?
        .unwrap_or(8080);

    let addr = format!("0.0.0.0:{port}");
    let listener = TcpListener::bind(&addr)
        .await
        .with_context(|| format!("bind {addr}"))?;
    tracing::info!(%addr, "ingestion-service listening");

    // Bucket name is safe to log; AWS_ACCESS_KEY_ID / AWS_SECRET_ACCESS_KEY
    // are deliberately NOT logged (they flow through
    // `AmazonS3Builder::from_env()` inside opendata-ingest).
    tracing::info!(bucket = %bucket, "ingestion-service started with OpendataIngestor");

    let app = ingestion_service::router();
    axum::serve(listener, app).await.context("axum::serve")?;
    Ok(())
}
