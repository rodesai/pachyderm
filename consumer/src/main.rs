//! Recall Consumer binary entrypoint.
//!
//! Responsibilities (M1-4):
//! - Initialize `tracing` from `RUST_LOG`.
//! - Load [`ConsumerConfig`] from the env; fail loudly on missing vars.
//! - Install SIGTERM + SIGINT handlers backed by a
//!   [`CancellationToken`].
//! - Call [`recall_consumer::run_forever`].
//!
//! The loop itself is library code under `recall_consumer::runner`.

use anyhow::Context;
use recall_consumer::{run_forever, ConsumerConfig};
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

    let cancel = CancellationToken::new();
    spawn_signal_handlers(cancel.clone());

    match run_forever(cfg, cancel).await {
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
