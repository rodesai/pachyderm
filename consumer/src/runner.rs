//! Consumer loop — fetches batches from a [`BatchSource`], logs them,
//! and acks.
//!
//! **M1-4 scope**: skeleton only. A future milestone will replace
//! `process_batch` with the real S3 put + embed + vector-upsert + DDB
//! write sequence from `PLAN.md` §3.5. The seam is kept narrow: the
//! current impl logs the batch and returns `Ok`, which is enough to
//! exercise the fetch → process → ack → sleep rhythm end-to-end.
//!
//! ## Trait seam
//!
//! [`BatchSource`] wraps a batch producer — the production impl that
//! adapts `opendata_ingest::Collector` lands in **M1-5** alongside the
//! raw-to-MinIO write (blocked this milestone by an upstream
//! `Duration::from_mins` usage that our pinned Rust 1.88 toolchain
//! rejects — see `consumer/Cargo.toml` for the full note). This
//! mirrors the `RecallIngestor` pattern from `ingestion-service` — a
//! one-impl trait whose only other caller is a test fake, which keeps
//! the `CLAUDE.md` "no speculative abstractions" rule honest: the next
//! PR adds the single real impl alongside.

#![allow(clippy::module_name_repetitions)]

use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

use crate::config::ConsumerConfig;

/// Errors the runner can surface back to the binary entrypoint.
#[derive(Debug, Error)]
pub enum RunError {
    /// Underlying source (Collector or test fake) returned an error.
    #[error("collector error: {0}")]
    Collector(#[source] anyhow::Error),
    /// Cancellation was observed mid-iteration — the runner has torn
    /// down cleanly and the binary should exit 0.
    #[error("cancelled")]
    Shutdown,
}

/// A single batch of entries pulled from the ingest manifest.
///
/// Mirrors the shape of `opendata_ingest::CollectedBatch` — kept
/// local to decouple the skeleton from the upstream types while the
/// toolchain-pin issue is resolved (see module doc). The production
/// `BatchSource` impl lands in M1-5 and will convert from
/// `CollectedBatch` to this local shape 1:1.
#[derive(Debug, Clone)]
pub struct Batch {
    /// Opaque byte entries from the data batch.
    pub entries: Vec<Bytes>,
    /// Queue sequence number of this batch. Passed back to
    /// [`BatchSource::ack`] after processing.
    pub sequence: u64,
    /// Object-storage location the batch was fetched from. Logged
    /// during processing for operator traceability.
    pub location: String,
}

/// Seam between the runner and the batch producer.
///
/// Production wires an `opendata_ingest::Collector` wrapper (M1-5).
/// Tests use the in-memory `ScriptedSource` defined in this module's
/// `#[cfg(test)] mod tests`.
#[async_trait]
pub trait BatchSource: Send + Sync {
    /// Fetch the next batch, if one is available.
    ///
    /// Mirrors `Collector::next_batch` — `Ok(None)` means "no work
    /// right now, come back later", which the runner handles by
    /// sleeping for `poll_interval_ms`.
    async fn next_batch(&self) -> Result<Option<Batch>, anyhow::Error>;
    /// Acknowledge processing of the batch with the given sequence
    /// number. Errors are treated as fatal.
    async fn ack(&self, sequence: u64) -> Result<(), anyhow::Error>;
}

/// The top-level consumer loop.
///
/// **M1-4 note**: the real `opendata_ingest::Collector` wire-up lands
/// in M1-5 — this entrypoint will at that point construct a
/// `CollectorSource { Collector }` from the env config and delegate to
/// [`run_forever_with_source`]. For M1-4 the binary refuses to start
/// with a clear error rather than silently looping against a stub
/// source.
///
/// # Errors
/// Returns `RunError::Collector` describing the pending wire-up. On
/// graceful shutdown returns `Ok(())`.
#[allow(dead_code)] // kept for the M1-5 wire-up; exercised via run_forever_with_source in tests
pub async fn run_forever(cfg: ConsumerConfig, _cancel: CancellationToken) -> Result<(), RunError> {
    Err(RunError::Collector(anyhow::anyhow!(
        "run_forever: Collector wire-up lands in M1-5 (config was: endpoint={}, bucket={}, poll_ms={})",
        cfg.s3_endpoint,
        cfg.s3_bucket_ingest,
        cfg.poll_interval_ms,
    )))
}

/// Drive the consumer loop against an arbitrary [`BatchSource`].
///
/// Factored out so tests can drive the same code path without
/// involving a real `Collector`.
///
/// # Errors
/// Propagates `RunError::Collector` from the source. `Ok(())` on
/// graceful cancel.
pub async fn run_forever_with_source<S: BatchSource>(
    source: &S,
    poll_interval: Duration,
    cancel: CancellationToken,
) -> Result<(), RunError> {
    loop {
        if cancel.is_cancelled() {
            tracing::info!("consumer: cancellation observed, exiting loop");
            return Ok(());
        }
        if let Some(seq) = run_one_iteration(source, poll_interval, cancel.clone()).await? {
            tracing::debug!(sequence = seq, "consumer: batch processed");
        }
        // `None` means either cancelled mid-sleep or no work — either way
        // the loop head will re-check the cancel token. No additional sleep.
    }
}

/// Run exactly one iteration of the consumer loop.
///
/// - On `Ok(Some(sequence))`: a batch was fetched, processed, and acked.
/// - On `Ok(None)`: either the queue was empty (we slept for
///   `poll_interval`) or cancellation fired during the sleep.
/// - On `Err(_)`: the source failed; the sequence is **not** acked so
///   a retry re-reads the same batch.
///
/// # Errors
/// Any error returned by the source — treated as fatal by
/// `run_forever_with_source`.
pub async fn run_one_iteration<S: BatchSource>(
    source: &S,
    poll_interval: Duration,
    cancel: CancellationToken,
) -> Result<Option<u64>, RunError> {
    let next = source.next_batch().await.map_err(RunError::Collector)?;
    match next {
        Some(batch) => {
            process_batch(&batch);
            source
                .ack(batch.sequence)
                .await
                .map_err(RunError::Collector)?;
            Ok(Some(batch.sequence))
        }
        None => {
            // Sleep, but wake immediately on cancel so Ctrl-C is snappy.
            tokio::select! {
                () = tokio::time::sleep(poll_interval) => Ok(None),
                () = cancel.cancelled() => Ok(None),
            }
        }
    }
}

/// Stub processor — M1-4 only logs the batch shape. S3 put, embed,
/// vector upsert, and DDB write all land in later milestones
/// (M1-5, M2-3, M2-4) per `PLAN.md` §3.5.
fn process_batch(batch: &Batch) {
    tracing::info!(
        sequence = batch.sequence,
        location = %batch.location,
        entries = batch.entries.len(),
        "consumer: received batch (skeleton — no S3/DDB/embed yet)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::sync::Mutex as StdMutex;

    /// In-memory test `BatchSource` with scripted behavior.
    ///
    /// Holds a FIFO of `next_batch` responses. Each response is either
    /// a batch to return, `None` (queue empty), or an injected error.
    /// `ack` appends to a list of observed acks.
    #[derive(Default)]
    struct ScriptedSource {
        pending: StdMutex<std::collections::VecDeque<Step>>,
        acks: StdMutex<Vec<u64>>,
        next_calls: AtomicUsize,
    }

    enum Step {
        Batch(Batch),
        None,
        Err(&'static str),
    }

    fn make_batch(sequence: u64) -> Batch {
        Batch {
            entries: vec![Bytes::from_static(b"payload")],
            sequence,
            location: format!("batches/{sequence:04}"),
        }
    }

    impl ScriptedSource {
        fn script(steps: Vec<Step>) -> Arc<Self> {
            Arc::new(Self {
                pending: StdMutex::new(steps.into_iter().collect()),
                acks: StdMutex::new(Vec::new()),
                next_calls: AtomicUsize::new(0),
            })
        }

        fn acks(&self) -> Vec<u64> {
            self.acks.lock().expect("acks lock").clone()
        }

        fn next_call_count(&self) -> usize {
            self.next_calls.load(Ordering::SeqCst)
        }
    }

    #[async_trait]
    impl BatchSource for ScriptedSource {
        async fn next_batch(&self) -> Result<Option<Batch>, anyhow::Error> {
            self.next_calls.fetch_add(1, Ordering::SeqCst);
            let step = self
                .pending
                .lock()
                .expect("pending lock")
                .pop_front()
                .unwrap_or(Step::None);
            match step {
                Step::Batch(b) => Ok(Some(b)),
                Step::None => Ok(None),
                Step::Err(msg) => Err(anyhow::anyhow!("{msg}")),
            }
        }

        async fn ack(&self, sequence: u64) -> Result<(), anyhow::Error> {
            self.acks.lock().expect("acks lock").push(sequence);
            Ok(())
        }
    }

    #[tokio::test]
    async fn should_process_and_ack_batches_in_sequence() {
        // given
        let source = ScriptedSource::script(vec![
            Step::Batch(make_batch(0)),
            Step::Batch(make_batch(1)),
            Step::Batch(make_batch(2)),
        ]);
        let cancel = CancellationToken::new();

        // when
        let seq0 = run_one_iteration(&*source, Duration::from_millis(1), cancel.clone())
            .await
            .expect("iter 0");
        let seq1 = run_one_iteration(&*source, Duration::from_millis(1), cancel.clone())
            .await
            .expect("iter 1");
        let seq2 = run_one_iteration(&*source, Duration::from_millis(1), cancel.clone())
            .await
            .expect("iter 2");

        // then
        assert_eq!(seq0, Some(0));
        assert_eq!(seq1, Some(1));
        assert_eq!(seq2, Some(2));
        assert_eq!(source.acks(), vec![0, 1, 2]);
    }

    #[tokio::test]
    async fn should_break_gracefully_on_cancel() {
        // given — queue is empty, so run_forever_with_source will enter the sleep branch
        let source = ScriptedSource::script(vec![Step::None, Step::None, Step::None]);
        let cancel = CancellationToken::new();

        // when — cancel before the call; run_forever_with_source returns immediately
        cancel.cancel();
        let res = run_forever_with_source(&*source, Duration::from_secs(60), cancel.clone()).await;

        // then
        assert!(matches!(res, Ok(())));
        assert!(source.acks().is_empty());
    }

    #[tokio::test]
    async fn should_return_collector_error_and_not_ack_when_processing_fails() {
        // given
        let source = ScriptedSource::script(vec![Step::Err("boom")]);
        let cancel = CancellationToken::new();

        // when
        let err = run_one_iteration(&*source, Duration::from_millis(1), cancel)
            .await
            .expect_err("collector error");

        // then
        match err {
            RunError::Collector(e) => assert!(e.to_string().contains("boom"), "got: {e}"),
            other @ RunError::Shutdown => panic!("expected Collector error, got {other:?}"),
        }
        assert!(
            source.acks().is_empty(),
            "ack must not fire when next_batch errored"
        );
    }

    #[tokio::test]
    async fn should_sleep_between_batches_when_next_batch_returns_none() {
        // given — queue yields None (triggering the sleep branch)
        let source = ScriptedSource::script(vec![Step::None]);
        let cancel = CancellationToken::new();

        // when
        let start = std::time::Instant::now();
        let out = run_one_iteration(&*source, Duration::from_millis(50), cancel.clone())
            .await
            .expect("iter");
        let elapsed = start.elapsed();

        // then
        assert_eq!(out, None, "None-branch must return Ok(None)");
        assert!(source.acks().is_empty(), "None-branch must not ack");
        assert_eq!(source.next_call_count(), 1);
        assert!(
            elapsed >= Duration::from_millis(40),
            "poll_interval of 50ms should have been observed (elapsed {elapsed:?})"
        );
    }

    #[tokio::test]
    async fn should_wake_sleep_immediately_on_cancel() {
        // given — empty queue, long poll interval, cancel fires after 10ms
        let source = ScriptedSource::script(vec![Step::None]);
        let cancel = CancellationToken::new();
        let cancel_clone = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            cancel_clone.cancel();
        });

        // when
        let start = std::time::Instant::now();
        let out = run_one_iteration(&*source, Duration::from_secs(60), cancel)
            .await
            .expect("iter");
        let elapsed = start.elapsed();

        // then
        assert_eq!(out, None);
        assert!(
            elapsed < Duration::from_secs(1),
            "cancel should pre-empt the long sleep (elapsed {elapsed:?})"
        );
    }

    #[tokio::test]
    async fn should_run_forever_until_cancel_processes_available_batches() {
        // given — source yields two batches then None; we cancel the loop after
        // observing both acks.
        let source = ScriptedSource::script(vec![
            Step::Batch(make_batch(0)),
            Step::Batch(make_batch(1)),
            Step::None,
        ]);
        let cancel = CancellationToken::new();
        let cancel_clone = cancel.clone();
        let source_clone: Arc<ScriptedSource> = source.clone();

        // when
        tokio::spawn(async move {
            // Poll until two acks have landed, then cancel.
            for _ in 0..50 {
                if source_clone.acks().len() >= 2 {
                    cancel_clone.cancel();
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            cancel_clone.cancel();
        });
        let res = run_forever_with_source(&*source, Duration::from_millis(20), cancel).await;

        // then
        assert!(matches!(res, Ok(())));
        assert_eq!(source.acks(), vec![0, 1]);
    }
}
