//! Integration-level coverage for the consumer runner loop.
//!
//! These tests exercise [`recall_consumer::run_forever`] /
//! `run_one_iteration` end-to-end via an in-memory [`BatchSource`] and
//! an in-memory [`MockWriter`] — no `MinIO`, no `DynamoDB-Local`, no
//! `opendata-ingest` wire-up (the real M1-5 path lives behind
//! `CollectorSource` + `Writer`; compose-smoke covers that integration
//! in M1-7).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use recall_consumer::runner::{
    run_forever_with_components, run_one_iteration, Batch, BatchSource, RunError,
};
use recall_consumer::writer::WriteError;
use recall_consumer::{EntryPayload, MockWriter};
use recall_schema::SessionMetadata;
use tokio_util::sync::CancellationToken;

// ---------- Scripted source -----------------------------------------------

/// Scripted in-memory source — same shape as the inline test harness in
/// `runner.rs` but duplicated here so the integration-test binary has a
/// self-contained fake (integration tests cannot reach into
/// `#[cfg(test)] mod test_support`).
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

fn meta(session_id: &str) -> SessionMetadata {
    SessionMetadata {
        session_id: session_id.into(),
        schema_version: 1,
        agent: "claude-code".into(),
        model: "claude-opus-4-7".into(),
        started_at: "2026-04-19T22:00:00Z".into(),
        finished_at: None,
        commit_shas: vec!["abc1234".into()],
        parent_session_id: None,
        repo: "rodesai/pachyderm".into(),
        branch: "main".into(),
        tags: vec!["worker-3".into()],
        ingested: false,
    }
}

fn make_entry(session_id: &str, document_id: &str, raw: &[u8]) -> Bytes {
    EntryPayload::encode(&meta(session_id), document_id, raw).expect("encode entry")
}

fn make_batch(sequence: u64, entries: Vec<Bytes>) -> Batch {
    Batch {
        entries,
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

// ---------- Tests ---------------------------------------------------------

#[tokio::test]
async fn should_process_and_ack_batches_in_sequence() {
    // given
    let source = ScriptedSource::script(vec![
        Step::Batch(make_batch(
            0,
            vec![make_entry("01JSCF3W3RCXMSRKNPMQR4T5V1", "d0", b"one")],
        )),
        Step::Batch(make_batch(
            1,
            vec![make_entry("01JSCF3W3RCXMSRKNPMQR4T5V2", "d1", b"two")],
        )),
        Step::Batch(make_batch(
            2,
            vec![make_entry("01JSCF3W3RCXMSRKNPMQR4T5V3", "d2", b"three")],
        )),
    ]);
    let writer = MockWriter::new();
    let cancel = CancellationToken::new();

    // when — drive the full loop until all three batches are acked, then cancel.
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
    let res =
        run_forever_with_components(&*source, &writer, Duration::from_millis(20), cancel).await;

    // then
    assert!(matches!(res, Ok(())), "loop must exit Ok on cancel");
    assert_eq!(source.acks(), vec![0, 1, 2]);
    assert_eq!(writer.calls().len(), 3);
}

#[tokio::test]
async fn should_break_gracefully_on_cancel() {
    // given — non-empty queue, but cancel pre-fires so loop exits before
    // any work happens.
    let source = ScriptedSource::script(vec![Step::Batch(make_batch(
        0,
        vec![make_entry("01JSCF3W3RCXMSRKNPMQR4T5V1", "d0", b"x")],
    ))]);
    let writer = MockWriter::new();
    let cancel = CancellationToken::new();

    // when
    cancel.cancel();
    let res = run_forever_with_components(&*source, &writer, Duration::from_secs(60), cancel).await;

    // then
    assert!(matches!(res, Ok(())));
    assert!(source.acks().is_empty(), "nothing acked before cancel");
    assert!(writer.calls().is_empty(), "nothing written before cancel");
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
    let writer = MockWriter::new();
    let cancel = CancellationToken::new();

    // when
    let err = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
        .await
        .expect_err("must propagate the error");

    // then
    match err {
        RunError::Collector(e) => assert!(
            e.to_string().contains("upstream boom"),
            "expected the upstream message to surface; got: {e}"
        ),
        other => panic!("expected RunError::Collector, got {other:?}"),
    }
    assert!(source.acks().is_empty(), "no ack when fetch errored");
    assert!(writer.calls().is_empty());
}

#[tokio::test]
async fn should_sleep_between_batches_when_next_batch_returns_none() {
    // given — no work, so the runner should honor `poll_interval`.
    let source = ScriptedSource::script(vec![Step::None]);
    let writer = MockWriter::new();
    let cancel = CancellationToken::new();

    // when
    let start = std::time::Instant::now();
    let out = run_one_iteration(&*source, &writer, Duration::from_millis(50), cancel)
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

#[tokio::test]
async fn should_write_raw_to_s3_before_ddb_row() {
    // given — MockWriter records did_s3 / did_ddb. When DDB is configured
    // to fail, a successful S3 step still flips did_s3=true, proving order.
    let source = ScriptedSource::script(vec![Step::Batch(make_batch(
        0,
        vec![make_entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "d0", b"hello")],
    ))]);
    let writer = MockWriter::new().fail_ddb("01JSCF3W3RCXMSRKNPMQR4T5VF");
    let cancel = CancellationToken::new();

    // when
    let err = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
        .await
        .expect_err("ddb fails");

    // then
    assert!(matches!(
        err,
        RunError::Write {
            source: WriteError::Ddb { .. },
            ..
        }
    ));
    let calls = writer.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].did_s3, "s3 must run first");
    assert!(!calls[0].did_ddb);
    assert!(source.acks().is_empty());
}

#[tokio::test]
async fn should_not_ack_when_s3_write_fails() {
    // given
    let source = ScriptedSource::script(vec![Step::Batch(make_batch(
        7,
        vec![make_entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "d0", b"x")],
    ))]);
    let writer = MockWriter::new().fail_s3("any");
    let cancel = CancellationToken::new();

    // when
    let err = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
        .await
        .expect_err("s3 fails");

    // then
    assert!(matches!(
        err,
        RunError::Write {
            source: WriteError::S3 { .. },
            ..
        }
    ));
    assert!(source.acks().is_empty());
}

#[tokio::test]
async fn should_not_ack_when_ddb_write_fails() {
    // given
    let source = ScriptedSource::script(vec![Step::Batch(make_batch(
        8,
        vec![make_entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "d0", b"x")],
    ))]);
    let writer = MockWriter::new().fail_ddb("01JSCF3W3RCXMSRKNPMQR4T5VF");
    let cancel = CancellationToken::new();

    // when
    let err = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
        .await
        .expect_err("ddb fails");

    // then
    assert!(matches!(
        err,
        RunError::Write {
            source: WriteError::Ddb { .. },
            ..
        }
    ));
    assert!(source.acks().is_empty());
}

#[tokio::test]
async fn should_ack_only_after_all_entries_in_batch_processed() {
    // given — two-entry batch; ack fires once, after both entries written.
    let source = ScriptedSource::script(vec![Step::Batch(make_batch(
        12,
        vec![
            make_entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "d0", b"one"),
            make_entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "d1", b"two"),
        ],
    ))]);
    let writer = MockWriter::new();
    let cancel = CancellationToken::new();

    // when
    let seq = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
        .await
        .expect("iter");

    // then
    assert_eq!(seq, Some(12));
    assert_eq!(source.acks(), vec![12]);
    let calls = writer.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|c| c.did_s3 && c.did_ddb));
}

#[tokio::test]
async fn should_handle_batch_with_multiple_entries_in_sequence() {
    // given
    let source = ScriptedSource::script(vec![Step::Batch(make_batch(
        99,
        vec![
            make_entry("01JSCF3W3RCXMSRKNPMQR4T5V1", "d0", b"first"),
            make_entry("01JSCF3W3RCXMSRKNPMQR4T5V2", "d1", b"second"),
            make_entry("01JSCF3W3RCXMSRKNPMQR4T5V3", "d2", b"third"),
        ],
    ))]);
    let writer = MockWriter::new();
    let cancel = CancellationToken::new();

    // when
    let seq = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
        .await
        .expect("iter");

    // then
    assert_eq!(seq, Some(99));
    let calls = writer.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].document_id, "d0");
    assert_eq!(calls[1].document_id, "d1");
    assert_eq!(calls[2].document_id, "d2");
}
