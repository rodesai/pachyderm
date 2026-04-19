//! Integration-level coverage for the consumer runner loop.
//!
//! These tests exercise [`recall_consumer::run_forever_with_source`]
//! end-to-end via an in-memory [`BatchSource`] — no `MinIO`, no `SlateDB`,
//! no `opendata-ingest` wire-up (that lands in M1-5).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use recall_consumer::runner::{
    run_forever_with_source, run_one_iteration, Batch, BatchSource, RunError,
};
use tokio_util::sync::CancellationToken;

/// Scripted in-memory source — same shape as the inline test harness in
/// `runner.rs` but duplicated here so the integration-test binary has a
/// self-contained fake (integration tests cannot reach into
/// `#[cfg(test)] mod tests`).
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

    fn next_calls(&self) -> usize {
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

    // when — drive the full `run_forever_with_source` loop until all batches
    // are acked, then cancel.
    let cancel_clone = cancel.clone();
    let source_clone: Arc<ScriptedSource> = source.clone();
    tokio::spawn(async move {
        for _ in 0..100 {
            if source_clone.acks().len() >= 3 {
                cancel_clone.cancel();
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        cancel_clone.cancel();
    });
    let res = run_forever_with_source(&*source, Duration::from_millis(20), cancel).await;

    // then
    assert!(matches!(res, Ok(())), "loop must exit Ok on cancel");
    assert_eq!(source.acks(), vec![0, 1, 2]);
}

#[tokio::test]
async fn should_break_gracefully_on_cancel() {
    // given — non-empty queue, but cancel pre-fires so loop exits before
    // any work happens.
    let source = ScriptedSource::script(vec![Step::Batch(make_batch(0))]);
    let cancel = CancellationToken::new();

    // when
    cancel.cancel();
    let res = run_forever_with_source(&*source, Duration::from_secs(60), cancel).await;

    // then
    assert!(matches!(res, Ok(())));
    assert!(source.acks().is_empty(), "nothing acked before cancel");
    assert_eq!(
        source.next_calls(),
        0,
        "next_batch never called when cancel precedes loop entry"
    );
}

#[tokio::test]
async fn should_return_collector_error_and_not_ack_when_processing_fails() {
    // given — first iteration errors.
    let source = ScriptedSource::script(vec![Step::Err("upstream boom")]);
    let cancel = CancellationToken::new();

    // when
    let err = run_one_iteration(&*source, Duration::from_millis(1), cancel)
        .await
        .expect_err("must propagate the error");

    // then
    match err {
        RunError::Collector(e) => assert!(
            e.to_string().contains("upstream boom"),
            "expected the upstream message to surface; got: {e}"
        ),
        other @ RunError::Shutdown => panic!("expected RunError::Collector, got {other:?}"),
    }
    assert!(source.acks().is_empty(), "no ack when fetch errored");
}

#[tokio::test]
async fn should_sleep_between_batches_when_next_batch_returns_none() {
    // given — no work, so the runner should honor `poll_interval`.
    let source = ScriptedSource::script(vec![Step::None]);
    let cancel = CancellationToken::new();

    // when
    let start = std::time::Instant::now();
    let out = run_one_iteration(&*source, Duration::from_millis(50), cancel)
        .await
        .expect("None branch is not an error");
    let elapsed = start.elapsed();

    // then
    assert_eq!(out, None);
    assert!(source.acks().is_empty());
    assert!(
        elapsed >= Duration::from_millis(40),
        "poll_interval of 50ms must be observed (got {elapsed:?})"
    );
}
