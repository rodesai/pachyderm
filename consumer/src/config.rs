//! Consumer configuration sourced from environment variables.
//!
//! Kept in its own module so tests can construct a [`ConsumerConfig`]
//! directly without going through the process environment.

use anyhow::{bail, Context};

/// Configuration for the Recall consumer loop.
///
/// Populated by [`ConsumerConfig::from_env`] in the binary entrypoint.
/// Tests construct instances directly via the public fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsumerConfig {
    /// Object-store endpoint URL (e.g. `MinIO` at `http://minio:9000` in
    /// compose, or a real S3 endpoint in Phase 2).
    pub s3_endpoint: String,
    /// Name of the ingest bucket — where `ingestion-service` writes data
    /// batches and the queue manifest that the [`Collector`](opendata_ingest::Collector)
    /// reads from.
    pub s3_bucket_ingest: String,
    /// How long the loop sleeps when `next_batch()` returns `None` (no
    /// work available). Must be positive.
    pub poll_interval_ms: u64,
}

/// Default value used when `RECALL_CONSUMER_BATCH_POLL_INTERVAL_MS` is unset.
pub const DEFAULT_POLL_INTERVAL_MS: u64 = 1000;

impl ConsumerConfig {
    /// Read the consumer configuration from the process environment.
    ///
    /// Fails loudly with a specific error message per missing or invalid
    /// variable — the binary entrypoint surfaces these as its
    /// exit-non-zero error path so operators can diagnose misconfigured
    /// deploys from logs alone.
    pub fn from_env() -> anyhow::Result<Self> {
        let s3_endpoint = std::env::var("RECALL_S3_ENDPOINT")
            .context("RECALL_S3_ENDPOINT must be set (e.g. `http://minio:9000` in compose)")?;
        let s3_bucket_ingest = std::env::var("RECALL_S3_BUCKET_INGEST")
            .context("RECALL_S3_BUCKET_INGEST must be set (e.g. `recall-ingest`)")?;
        let poll_interval_ms = match std::env::var("RECALL_CONSUMER_BATCH_POLL_INTERVAL_MS") {
            Ok(raw) => raw
                .parse::<u64>()
                .context("RECALL_CONSUMER_BATCH_POLL_INTERVAL_MS must be a non-negative integer")?,
            Err(std::env::VarError::NotPresent) => DEFAULT_POLL_INTERVAL_MS,
            Err(e) => {
                return Err(e).context("RECALL_CONSUMER_BATCH_POLL_INTERVAL_MS is invalid UTF-8")
            }
        };

        let cfg = Self {
            s3_endpoint,
            s3_bucket_ingest,
            poll_interval_ms,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    fn validate(&self) -> anyhow::Result<()> {
        if self.s3_endpoint.trim().is_empty() {
            bail!("RECALL_S3_ENDPOINT must be a non-empty string");
        }
        if self.s3_bucket_ingest.trim().is_empty() {
            bail!("RECALL_S3_BUCKET_INGEST must be a non-empty string");
        }
        if self.poll_interval_ms == 0 {
            bail!("RECALL_CONSUMER_BATCH_POLL_INTERVAL_MS must be > 0");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Serialize env-var mutation across tests so they don't race. Cargo
    // runs tests in the same module on the same process, and `std::env`
    // is shared state — a parallel test that reads `RECALL_S3_ENDPOINT`
    // would see another test's write without this lock.
    use std::sync::Mutex;
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn with_env_guard<F: FnOnce()>(f: F) {
        let _g = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Clear known keys to start from a deterministic state.
        for key in [
            "RECALL_S3_ENDPOINT",
            "RECALL_S3_BUCKET_INGEST",
            "RECALL_CONSUMER_BATCH_POLL_INTERVAL_MS",
        ] {
            std::env::remove_var(key);
        }
        f();
        for key in [
            "RECALL_S3_ENDPOINT",
            "RECALL_S3_BUCKET_INGEST",
            "RECALL_CONSUMER_BATCH_POLL_INTERVAL_MS",
        ] {
            std::env::remove_var(key);
        }
    }

    #[test]
    fn should_reject_zero_poll_interval() {
        // given
        let cfg = ConsumerConfig {
            s3_endpoint: "http://minio:9000".into(),
            s3_bucket_ingest: "recall-ingest".into(),
            poll_interval_ms: 0,
        };

        // when
        let err = cfg
            .validate()
            .expect_err("zero poll interval must be rejected");

        // then
        assert!(
            err.to_string().contains("POLL_INTERVAL_MS must be > 0"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn should_reject_empty_bucket_name() {
        // given
        let cfg = ConsumerConfig {
            s3_endpoint: "http://minio:9000".into(),
            s3_bucket_ingest: "   ".into(),
            poll_interval_ms: 1000,
        };

        // when
        let err = cfg.validate().expect_err("empty bucket must be rejected");

        // then
        assert!(
            err.to_string().contains("S3_BUCKET_INGEST"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn should_construct_config_from_env() {
        with_env_guard(|| {
            // given
            std::env::set_var("RECALL_S3_ENDPOINT", "http://minio:9000");
            std::env::set_var("RECALL_S3_BUCKET_INGEST", "recall-ingest");
            std::env::set_var("RECALL_CONSUMER_BATCH_POLL_INTERVAL_MS", "250");

            // when
            let cfg = ConsumerConfig::from_env().expect("valid env");

            // then
            assert_eq!(cfg.s3_endpoint, "http://minio:9000");
            assert_eq!(cfg.s3_bucket_ingest, "recall-ingest");
            assert_eq!(cfg.poll_interval_ms, 250);
        });
    }

    #[test]
    fn should_default_poll_interval_when_unset() {
        with_env_guard(|| {
            std::env::set_var("RECALL_S3_ENDPOINT", "http://minio:9000");
            std::env::set_var("RECALL_S3_BUCKET_INGEST", "recall-ingest");

            let cfg = ConsumerConfig::from_env().expect("valid env");

            assert_eq!(cfg.poll_interval_ms, DEFAULT_POLL_INTERVAL_MS);
        });
    }

    #[test]
    fn should_error_when_endpoint_missing() {
        with_env_guard(|| {
            std::env::set_var("RECALL_S3_BUCKET_INGEST", "recall-ingest");

            let err = ConsumerConfig::from_env().expect_err("missing endpoint");

            assert!(
                err.to_string().contains("RECALL_S3_ENDPOINT"),
                "unexpected error: {err}"
            );
        });
    }
}
