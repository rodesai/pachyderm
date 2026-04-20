//! Recall Consumer binary entrypoint.
//!
//! M1-5 responsibilities:
//! - Initialize `tracing` from `RUST_LOG`.
//! - Load [`ConsumerConfig`] from the env; fail loudly on missing vars.
//! - Build a [`CollectorSource`] (reads from the ingest bucket) and a
//!   [`Writer`] (writes raw → `MinIO` + row → DDB).
//! - Install SIGTERM + SIGINT handlers backed by a
//!   [`CancellationToken`].
//! - Call [`recall_consumer::run_forever`] with both components wired in.
//!
//! Misconfigured env or an unreachable MinIO/DDB surfaces as a non-zero
//! exit with a targeted diagnostic — no silent retry loops.

use std::sync::Arc;

use anyhow::Context;
use recall_consumer::{
    run_forever, BatchSource, CollectorSource, CollectorSourceConfig, ConsumerConfig, EntryWriter,
    Writer,
};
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

    // Writer — raw → MinIO + row → DDB.
    let writer: Arc<dyn EntryWriter> = Arc::new(
        Writer::from_env()
            .await
            .context("construct Writer from env (MinIO + DDB endpoints)")?,
    );

    // Source — `opendata_ingest::Collector` wrapped in a BatchSource.
    // Uses the ingest bucket (NOT the raw bucket) — same split as
    // PLAN §5.1: `recall-ingest` vs `recall-raw`.
    let region = std::env::var("AWS_REGION").unwrap_or_else(|_| "us-east-1".to_string());
    let source_cfg = CollectorSourceConfig::new(region, cfg.s3_bucket_ingest.clone());
    let source: Arc<dyn BatchSource> = Arc::new(
        CollectorSource::new(source_cfg)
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
