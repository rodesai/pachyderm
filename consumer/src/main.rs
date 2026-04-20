//! Recall Consumer binary entrypoint.
//!
//! M2-3 responsibilities:
//! - Initialize `tracing` from `RUST_LOG`.
//! - Load [`ConsumerConfig`] from the env; fail loudly on missing vars.
//! - Build a [`CollectorSource`] (reads from the ingest bucket), a
//!   [`Writer`] (S3 → chunk/embed → vector upsert → DDB), and wire in
//!   the default [`MockEmbedder`] (per the M2-1 decision — real embedding
//!   providers land in Phase 2 / D2), [`HttpVectorClient`], and the
//!   default [`ChunkerBundle`].
//! - Install SIGTERM + SIGINT handlers backed by a
//!   [`CancellationToken`].
//! - Call [`recall_consumer::run_forever`] with every component wired in.
//!
//! Misconfigured env or an unreachable `MinIO` / DDB / `opendata-vector`
//! surfaces as a non-zero exit with a targeted diagnostic — no silent
//! retry loops.

use std::sync::Arc;

use anyhow::Context;
use recall_consumer::{
    default_bundle, read_last_acked_sequence, run_forever, BatchSource, CollectorSource,
    CollectorSourceConfig, ConsumerConfig, EntryWriter, HttpVectorClient, VectorClient, Writer,
};
use recall_embed::{Embedder, MockEmbedder};
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cfg = ConsumerConfig::from_env().context("load ConsumerConfig from env")?;
    tracing::info!(
        endpoint = %cfg.s3_endpoint,
        bucket = %cfg.s3_bucket_ingest,
        poll_ms = cfg.poll_interval_ms,
        "recall-consumer: starting"
    );

    // Embedder — Phase 1 default is MockEmbedder (deterministic, no
    // network). Real Voyage / Claude embedders wire in during Phase 2/D2
    // by changing this single construction site.
    let embedder: Arc<dyn Embedder> = Arc::new(MockEmbedder::default_1024());

    // Vector client — reqwest against opendata-vector's `/api/v1/vector/write`
    // endpoint. Wire contract matches upstream's JsonWriteRequest exactly
    // (see consumer/src/vector_client.rs for the deep dive).
    let vector_client: Arc<dyn VectorClient> = Arc::new(
        HttpVectorClient::from_env()
            .context("construct HttpVectorClient from env (RECALL_VECTOR_ENDPOINT)")?,
    );

    // Chunker — default bundle: SingleChunk for summary/prompt/issue,
    // TokenWindow(1000,100) for session logs.
    let chunker = Arc::new(default_bundle());

    // Writer — raw → MinIO + chunk/embed → vector upsert → row → DDB.
    let writer_concrete = Writer::from_env(embedder, vector_client, chunker)
        .await
        .context("construct Writer from env (MinIO + DDB endpoints)")?;

    // M2-5 exactly-once restart: read the last-acked batch sequence off
    // the `__CHECKPOINT__` sentinel DDB row BEFORE constructing the
    // CollectorSource, so we can hand the offset to
    // `Collector::new(Some(seq))`. `None` on first run (checkpoint row
    // absent) is the cold-start path.
    let last_acked = read_last_acked_sequence(
        writer_concrete.ddb_client(),
        writer_concrete.ddb_sessions_table(),
    )
    .await
    .context("read __CHECKPOINT__ sentinel from DDB")?;
    if let Some(seq) = last_acked {
        tracing::info!(
            last_acked_sequence = seq,
            "recall-consumer: resuming from DDB checkpoint"
        );
    } else {
        tracing::info!("recall-consumer: no DDB checkpoint (first run)");
    }

    let writer: Arc<dyn EntryWriter> = Arc::new(writer_concrete);

    // Source — `opendata_ingest::Collector` wrapped in a BatchSource.
    // Uses the ingest bucket (NOT the raw bucket) — same split as
    // PLAN §5.1: `recall-ingest` vs `recall-raw`.
    let region = std::env::var("AWS_REGION").unwrap_or_else(|_| "us-east-1".to_string());
    let source_cfg = CollectorSourceConfig::new(region, cfg.s3_bucket_ingest.clone());
    let source: Arc<dyn BatchSource> = Arc::new(
        CollectorSource::new(source_cfg, last_acked)
            .await
            .context("construct CollectorSource (opendata_ingest::Collector)")?,
    );

    let cancel = CancellationToken::new();
    spawn_signal_handlers(cancel.clone());

    match run_forever(cfg, source, writer, cancel).await {
        Ok(()) => {
            tracing::info!("recall-consumer: graceful shutdown");
            Ok(())
        }
        Err(e) => Err(anyhow::anyhow!("recall-consumer: fatal: {e}")),
    }
}

/// Cancel the token on either SIGINT (Ctrl-C) or SIGTERM.
///
/// Both signals are installed unconditionally — tokio's `ctrl_c`
/// covers SIGINT portably; the unix-only `SignalKind::terminate()`
/// stream gives us SIGTERM for the systemd / container lifecycle.
/// Whichever fires first cancels the shared token.
fn spawn_signal_handlers(cancel: CancellationToken) {
    let cancel_ctrlc = cancel.clone();
    tokio::spawn(async move {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %e, "ctrl_c handler failed; cancelling anyway");
        } else {
            tracing::info!("SIGINT received — cancelling");
        }
        cancel_ctrlc.cancel();
    });

    #[cfg(unix)]
    {
        let cancel_term = cancel;
        tokio::spawn(async move {
            use tokio::signal::unix::{signal, SignalKind};
            match signal(SignalKind::terminate()) {
                Ok(mut stream) => {
                    let _ = stream.recv().await;
                    tracing::info!("SIGTERM received — cancelling");
                    cancel_term.cancel();
                }
                Err(e) => {
                    tracing::error!(error = %e, "failed to install SIGTERM handler");
                }
            }
        });
    }
}
