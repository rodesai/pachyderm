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

    let port: u16 = std::env::var("RECALL_INGESTION_PORT")
        .ok()
        .map(|s| s.parse())
        .transpose()
        .context("RECALL_INGESTION_PORT must be a valid u16")?
        .unwrap_or(8080);

    // Phase-1 note: `router()` currently wires a `MockIngestor` rather than
    // the real `opendata_ingest::Ingestor` because the upstream crate
    // requires `edition = "2024"` (Rust ≥ 1.85) and our toolchain is
    // pinned at 1.82.0. The concrete `OpendataIngestor` lands as a drop-in
    // follow-up once the toolchain bump is approved. See `state/blocked.md`.
    tracing::warn!(
        "ingestion-service: starting with MockIngestor (opendata-ingest wiring \
         blocked on edition2024 — see state/blocked.md)"
    );

    let addr = format!("0.0.0.0:{port}");
    let listener = TcpListener::bind(&addr)
        .await
        .with_context(|| format!("bind {addr}"))?;
    tracing::info!(%addr, "ingestion-service listening");

    let app = ingestion_service::router();
    axum::serve(listener, app).await.context("axum::serve")?;
    Ok(())
}
