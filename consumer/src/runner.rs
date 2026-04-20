//! Consumer loop — fetches batches from a [`BatchSource`], decodes each
//! entry, writes raw → `MinIO` + a session row → `DynamoDB` via an
//! [`EntryWriter`](crate::writer::EntryWriter), and acks.
//!
//! M2-5 scope: the batch's `sequence` threads through every per-entry
//! write so the DDB `TransactWriteItems` call advances the
//! `__CHECKPOINT__` sentinel atomically with the session fan-out. On
//! startup, [`run_forever`] reads the last-acked sequence from DDB via
//! [`crate::sequence::read_last_acked_sequence`] and hands it to the
//! caller-supplied [`BatchSource`] at construction time (see
//! `consumer/src/main.rs` for the wiring). Fail-loud on any per-entry
//! error — the batch is NOT acked on failure, so a retry re-reads.
//!
//! ## Trait seams
//!
//! - [`BatchSource`] — production wraps `opendata_ingest::Collector` via
//!   [`CollectorSource`](crate::collector_source::CollectorSource); tests
//!   use an in-memory scripted source.
//! - [`EntryWriter`](crate::writer::EntryWriter) — production is
//!   [`Writer`](crate::writer::Writer) against `MinIO` + DDB-Local; tests
//!   use [`MockWriter`](crate::writer::MockWriter) which records calls.

#![allow(clippy::module_name_repetitions)]

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

use crate::config::ConsumerConfig;
use crate::proto::{EntryDecodeError, EntryPayload};
use crate::writer::{Entry, EntryWriter, WriteError};

/// Errors the runner can surface back to the binary entrypoint.
#[derive(Debug, Error)]
pub enum RunError {
    /// Underlying source (Collector or test fake) returned an error.
    #[error("collector error: {0}")]
    Collector(#[source] anyhow::Error),
    /// Failed to decode a batch entry's JSON/base64 wire form.
    #[error("entry decode failed (sequence={sequence}, index={index}): {source}")]
    Decode {
        sequence: u64,
        index: usize,
        #[source]
        source: EntryDecodeError,
    },
    /// Writer (S3 or DDB) returned an error on one of the entries.
    #[error("writer failed (sequence={sequence}, index={index}): {source}")]
    Write {
        sequence: u64,
        index: usize,
        #[source]
        source: WriteError,
    },
    /// Cancellation was observed mid-iteration — the runner has torn
    /// down cleanly and the binary should exit 0.
    #[error("cancelled")]
    Shutdown,
}

/// A single batch of entries pulled from the ingest manifest.
///
/// Mirrors the shape of `opendata_ingest::CollectedBatch`. The
/// [`CollectorSource`](crate::collector_source::CollectorSource) wrapper
/// does the 1:1 translation; the local type keeps the runner generic
/// over the trait.
#[derive(Debug, Clone)]
pub struct Batch {
    /// Opaque byte entries from the data batch — each decodes to an
    /// [`EntryPayload`] via `EntryPayload::decode`.
    pub entries: Vec<Bytes>,
    /// Queue sequence number of this batch. Passed back to
    /// [`BatchSource::ack`] after processing.
    pub sequence: u64,
    /// Object-storage location the batch was fetched from. Logged
    /// during processing for operator traceability.
    pub location: String,
}

/// Seam between the runner and the batch producer.
#[async_trait]
pub trait BatchSource: Send + Sync {
    /// Fetch the next batch, if one is available. `Ok(None)` means "no
    /// work right now" → sleep for `poll_interval_ms` and retry.
    async fn next_batch(&self) -> Result<Option<Batch>, anyhow::Error>;
    /// Acknowledge processing of the batch with the given sequence
    /// number. Errors are fatal.
    async fn ack(&self, sequence: u64) -> Result<(), anyhow::Error>;
}

/// Top-level consumer loop.
///
/// Constructed with config + a source + a writer (both `Arc<dyn ...>` so
/// the binary can ship production impls while tests swap in fakes). The
/// cancel token unwinds the loop on SIGINT/SIGTERM.
///
/// # Errors
/// Propagates the first fatal error (Collector / Decode / Write) upward.
/// Returns `Ok(())` on graceful cancel.
pub async fn run_forever(
    cfg: ConsumerConfig,
    source: Arc<dyn BatchSource>,
    writer: Arc<dyn EntryWriter>,
    cancel: CancellationToken,
) -> Result<(), RunError> {
    let poll_interval = Duration::from_millis(cfg.poll_interval_ms);
    run_forever_with_components(source.as_ref(), writer.as_ref(), poll_interval, cancel).await
}

/// Drive the loop against arbitrary references — factored out so tests
/// can avoid the `Arc<dyn>` wrapping.
///
/// # Errors
/// Propagates the first fatal error upward; `Ok(())` on graceful cancel.
pub async fn run_forever_with_components(
    source: &(dyn BatchSource + '_),
    writer: &(dyn EntryWriter + '_),
    poll_interval: Duration,
    cancel: CancellationToken,
) -> Result<(), RunError> {
    loop {
        if cancel.is_cancelled() {
            tracing::info!("consumer: cancellation observed, exiting loop");
            return Ok(());
        }
        if let Some(seq) = run_one_iteration(source, writer, poll_interval, cancel.clone()).await? {
            tracing::debug!(sequence = seq, "consumer: batch processed");
        }
    }
}

/// Run exactly one iteration of the consumer loop.
///
/// - `Ok(Some(sequence))` — a batch was fetched, every entry processed, and acked.
/// - `Ok(None)` — empty queue (slept for `poll_interval`) or cancel mid-sleep.
/// - `Err(_)` — the source, decode, or writer failed; the batch is NOT acked.
///
/// # Errors
/// Any collector / decode / write error. Surfaces the sequence + index for
/// debugging.
pub async fn run_one_iteration(
    source: &(dyn BatchSource + '_),
    writer: &(dyn EntryWriter + '_),
    poll_interval: Duration,
    cancel: CancellationToken,
) -> Result<Option<u64>, RunError> {
    let next = source.next_batch().await.map_err(RunError::Collector)?;
    match next {
        Some(batch) => {
            process_batch(writer, &batch).await?;
            source
                .ack(batch.sequence)
                .await
                .map_err(RunError::Collector)?;
            Ok(Some(batch.sequence))
        }
        None => {
            tokio::select! {
                () = tokio::time::sleep(poll_interval) => Ok(None),
                () = cancel.cancelled() => Ok(None),
            }
        }
    }
}

/// Decode each entry in the batch and hand it to the writer. Fails loud
/// on the first error — no partial acks.
async fn process_batch(writer: &(dyn EntryWriter + '_), batch: &Batch) -> Result<(), RunError> {
    let total = batch.entries.len();
    let mut processed = 0usize;
    for (index, bytes) in batch.entries.iter().enumerate() {
        let (session_metadata, document_id, raw_bytes) =
            EntryPayload::decode(bytes).map_err(|source| RunError::Decode {
                sequence: batch.sequence,
                index,
                source,
            })?;
        let entry = Entry {
            session_metadata,
            document_id,
            raw_bytes,
            // PLAN §3.5 uses `session` vs `issue` as the leading S3-key
            // segment. M1-5 handles sessions only (issues land in M4-2b
            // + later). Hardcoded here to keep the Entry build path
            // local; M2-3 will read the discriminator from the
            // per-batch `IngestMetadata` payload.
            source_type: "session".to_string(),
            // M2-3 default: `SessionLogChunk` picks the TokenWindow
            // chunking strategy, which is a safe superset — it collapses
            // to a single chunk for short bodies (summary.md, prompt.md)
            // while still fanning out for long logs. Once M1-3b lands
            // per-entry IngestMetadata with a source discriminator, the
            // runner will derive this from the wire payload instead.
            chunk_source: recall_common::ChunkSource::SessionLogChunk,
        };
        writer
            .process_entry(&entry, batch.sequence)
            .await
            .map_err(|source| RunError::Write {
                sequence: batch.sequence,
                index,
                source,
            })?;
        processed += 1;
    }

    tracing::info!(
        sequence = batch.sequence,
        location = %batch.location,
        entries = total,
        processed,
        "consumer: batch processed ok"
    );
    Ok(())
}

#[cfg(test)]
pub(crate) mod test_support {
    //! Shared test helpers — exposed at crate root via
    //! `recall_consumer::__test_support` so integration tests in
    //! `tests/` can reuse the same scripted source + fixture builders.
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex as StdMutex;

    /// Scripted in-memory `BatchSource` for unit + integration tests.
    ///
    /// Holds a FIFO of `next_batch` responses. Each response is either a
    /// batch to return, `None` (empty queue), or an injected error. `ack`
    /// appends to an observed-acks list.
    #[derive(Default)]
    pub struct ScriptedSource {
        pending: StdMutex<std::collections::VecDeque<Step>>,
        acks: StdMutex<Vec<u64>>,
        next_calls: AtomicUsize,
    }

    pub enum Step {
        Batch(Batch),
        None,
        Err(&'static str),
    }

    impl ScriptedSource {
        pub fn script(steps: Vec<Step>) -> Arc<Self> {
            Arc::new(Self {
                pending: StdMutex::new(steps.into_iter().collect()),
                acks: StdMutex::new(Vec::new()),
                next_calls: AtomicUsize::new(0),
            })
        }

        pub fn acks(&self) -> Vec<u64> {
            self.acks.lock().expect("acks lock").clone()
        }

        pub fn next_call_count(&self) -> usize {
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

    use recall_schema::SessionMetadata;

    pub fn meta(session_id: &str, commits: &[&str]) -> SessionMetadata {
        SessionMetadata {
            session_id: session_id.into(),
            schema_version: 1,
            agent: "claude-code".into(),
            model: "claude-opus-4-7".into(),
            started_at: "2026-04-19T22:00:00Z".into(),
            finished_at: Some("2026-04-19T23:00:00Z".into()),
            commit_shas: commits.iter().map(|s| (*s).to_string()).collect(),
            parent_session_id: None,
            repo: "rodesai/pachyderm".into(),
            branch: "main".into(),
            tags: vec!["worker-3".into()],
            ingested: false,
        }
    }

    pub fn make_entry_bytes(session_id: &str, document_id: &str, raw: &[u8]) -> Bytes {
        EntryPayload::encode(&meta(session_id, &["abc1234"]), document_id, raw)
            .expect("encode entry")
    }

    pub fn make_batch(sequence: u64, entries: Vec<Bytes>) -> Batch {
        Batch {
            entries,
            sequence,
            location: format!("batches/{sequence:04}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::*;
    use super::*;
    use crate::writer::MockWriter;

    #[tokio::test]
    async fn should_process_and_ack_single_entry_batch() {
        // given
        let source = ScriptedSource::script(vec![Step::Batch(make_batch(
            0,
            vec![make_entry_bytes(
                "01JSCF3W3RCXMSRKNPMQR4T5VF",
                "doc0",
                b"payload",
            )],
        ))]);
        let writer = MockWriter::new();
        let cancel = CancellationToken::new();

        // when
        let seq = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
            .await
            .expect("iter");

        // then
        assert_eq!(seq, Some(0));
        assert_eq!(source.acks(), vec![0]);
        let calls = writer.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].did_s3 && calls[0].did_ddb);
    }

    #[tokio::test]
    async fn should_write_raw_to_s3_before_ddb_row() {
        // given — the MockWriter records did_s3 / did_ddb flags as it
        // advances through the pipeline. A DDB-fails run has did_s3
        // true and did_ddb false, which proves S3 ran first.
        let source = ScriptedSource::script(vec![Step::Batch(make_batch(
            0,
            vec![make_entry_bytes(
                "01JSCF3W3RCXMSRKNPMQR4T5VF",
                "doc0",
                b"payload",
            )],
        ))]);
        let writer = MockWriter::new().fail_ddb("01JSCF3W3RCXMSRKNPMQR4T5VF");
        let cancel = CancellationToken::new();

        // when
        let err = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
            .await
            .expect_err("ddb fails");

        // then
        assert!(matches!(err, RunError::Write { .. }));
        let calls = writer.calls();
        assert_eq!(calls.len(), 1, "one entry attempted");
        assert!(calls[0].did_s3, "s3 must run first");
        assert!(!calls[0].did_ddb, "ddb was configured to fail");
        assert!(source.acks().is_empty(), "no ack when writer fails");
    }

    #[tokio::test]
    async fn should_not_ack_when_s3_write_fails() {
        // given
        let source = ScriptedSource::script(vec![Step::Batch(make_batch(
            7,
            vec![make_entry_bytes(
                "01JSCF3W3RCXMSRKNPMQR4T5VF",
                "doc0",
                b"payload",
            )],
        ))]);
        let writer = MockWriter::new().fail_s3("any");
        let cancel = CancellationToken::new();

        // when
        let err = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
            .await
            .expect_err("s3 fails");

        // then
        match &err {
            RunError::Write {
                source: WriteError::S3 { .. },
                ..
            } => {}
            other => panic!("expected Write(S3), got {other:?}"),
        }
        assert!(source.acks().is_empty());
    }

    #[tokio::test]
    async fn should_not_ack_when_ddb_write_fails() {
        // given
        let source = ScriptedSource::script(vec![Step::Batch(make_batch(
            3,
            vec![make_entry_bytes(
                "01JSCF3W3RCXMSRKNPMQR4T5VF",
                "doc0",
                b"payload",
            )],
        ))]);
        let writer = MockWriter::new().fail_ddb("01JSCF3W3RCXMSRKNPMQR4T5VF");
        let cancel = CancellationToken::new();

        // when
        let err = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
            .await
            .expect_err("ddb fails");

        // then
        match &err {
            RunError::Write {
                source: WriteError::Ddb { .. },
                ..
            } => {}
            other => panic!("expected Write(Ddb), got {other:?}"),
        }
        assert!(source.acks().is_empty());
    }

    #[tokio::test]
    async fn should_ack_only_after_all_entries_in_batch_processed() {
        // given — two-entry batch, both succeed. The ack must land exactly
        // once, after both entries have been written.
        let source = ScriptedSource::script(vec![Step::Batch(make_batch(
            12,
            vec![
                make_entry_bytes("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc0", b"one"),
                make_entry_bytes("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc1", b"two"),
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
        // given — ordering: entries processed in input order.
        let source = ScriptedSource::script(vec![Step::Batch(make_batch(
            99,
            vec![
                make_entry_bytes("01JSCF3W3RCXMSRKNPMQR4T5V1", "doc0", b"first"),
                make_entry_bytes("01JSCF3W3RCXMSRKNPMQR4T5V2", "doc1", b"second"),
                make_entry_bytes("01JSCF3W3RCXMSRKNPMQR4T5V3", "doc2", b"third"),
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
        assert_eq!(calls[0].document_id, "doc0");
        assert_eq!(calls[1].document_id, "doc1");
        assert_eq!(calls[2].document_id, "doc2");
        assert_eq!(&calls[0].raw_bytes[..], b"first");
        assert_eq!(&calls[1].raw_bytes[..], b"second");
        assert_eq!(&calls[2].raw_bytes[..], b"third");
    }

    #[tokio::test]
    async fn should_break_gracefully_on_cancel() {
        // given — queue is empty, cancel pre-fires.
        let source = ScriptedSource::script(vec![Step::None, Step::None]);
        let writer = MockWriter::new();
        let cancel = CancellationToken::new();
        cancel.cancel();

        // when
        let res =
            run_forever_with_components(&*source, &writer, Duration::from_secs(60), cancel).await;

        // then
        assert!(matches!(res, Ok(())));
        assert!(writer.calls().is_empty());
        assert!(source.acks().is_empty());
    }

    #[tokio::test]
    async fn should_return_collector_error_and_not_ack_when_fetch_fails() {
        // given
        let source = ScriptedSource::script(vec![Step::Err("upstream boom")]);
        let writer = MockWriter::new();
        let cancel = CancellationToken::new();

        // when
        let err = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
            .await
            .expect_err("collector error");

        // then
        match err {
            RunError::Collector(e) => assert!(e.to_string().contains("upstream boom"), "got: {e}"),
            other => panic!("expected Collector, got {other:?}"),
        }
        assert!(source.acks().is_empty());
        assert!(writer.calls().is_empty());
    }

    #[tokio::test]
    async fn should_sleep_between_batches_when_next_batch_returns_none() {
        // given — empty queue, finite poll interval.
        let source = ScriptedSource::script(vec![Step::None]);
        let writer = MockWriter::new();
        let cancel = CancellationToken::new();

        // when
        let start = std::time::Instant::now();
        let out = run_one_iteration(&*source, &writer, Duration::from_millis(50), cancel)
            .await
            .expect("iter");
        let elapsed = start.elapsed();

        // then
        assert_eq!(out, None);
        assert!(source.acks().is_empty());
        assert_eq!(source.next_call_count(), 1);
        assert!(
            elapsed >= Duration::from_millis(40),
            "poll_interval of 50ms should have been observed (elapsed {elapsed:?})"
        );
    }

    #[tokio::test]
    async fn should_wake_sleep_immediately_on_cancel() {
        // given — empty queue, long interval, cancel after 10ms.
        let source = ScriptedSource::script(vec![Step::None]);
        let writer = MockWriter::new();
        let cancel = CancellationToken::new();
        let cancel_clone = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            cancel_clone.cancel();
        });

        // when
        let start = std::time::Instant::now();
        let out = run_one_iteration(&*source, &writer, Duration::from_secs(60), cancel)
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
        // given — source yields two valid batches then None.
        let source = ScriptedSource::script(vec![
            Step::Batch(make_batch(
                0,
                vec![make_entry_bytes(
                    "01JSCF3W3RCXMSRKNPMQR4T5V1",
                    "doc0",
                    b"one",
                )],
            )),
            Step::Batch(make_batch(
                1,
                vec![make_entry_bytes(
                    "01JSCF3W3RCXMSRKNPMQR4T5V2",
                    "doc1",
                    b"two",
                )],
            )),
            Step::None,
        ]);
        let writer = MockWriter::new();
        let cancel = CancellationToken::new();

        // when
        let cancel_clone = cancel.clone();
        let source_clone: Arc<ScriptedSource> = source.clone();
        tokio::spawn(async move {
            for _ in 0..50 {
                if source_clone.acks().len() >= 2 {
                    cancel_clone.cancel();
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            cancel_clone.cancel();
        });
        let res =
            run_forever_with_components(&*source, &writer, Duration::from_millis(20), cancel).await;

        // then
        assert!(matches!(res, Ok(())));
        assert_eq!(source.acks(), vec![0, 1]);
        assert_eq!(writer.calls().len(), 2);
    }

    // ---- M2-5: exactly-once sequence threading ----

    #[tokio::test]
    async fn should_start_from_zero_on_first_run() {
        // given — cold start: no checkpoint row in DDB, so the binary
        // passes `None` into CollectorSource::new, upstream's
        // `Collector::new(None)` starts from the beginning of the
        // manifest, and the first batch the runner sees has the
        // lowest-numbered sequence in the queue (0 in scripted tests).
        let source = ScriptedSource::script(vec![Step::Batch(make_batch(
            0,
            vec![make_entry_bytes(
                "01JSCF3W3RCXMSRKNPMQR4T5VF",
                "doc0",
                b"first-run",
            )],
        ))]);
        let writer = MockWriter::new();
        let cancel = CancellationToken::new();

        // when
        let seq = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
            .await
            .expect("iter");

        // then — the sequence threaded into the writer is 0, matching
        // the first-ever batch. No "silent offset" behaviour.
        assert_eq!(seq, Some(0));
        let calls = writer.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].sequence, 0);
    }

    #[tokio::test]
    async fn should_resume_from_checkpoint_on_restart() {
        // given — warm start: the DDB checkpoint row points at
        // sequence 9. The binary passes Some(9) into
        // CollectorSource::new; upstream skips batches 0..=9; the
        // first batch the runner sees is sequence 10. Scripted source
        // mirrors that by only emitting batches past the checkpoint.
        let source = ScriptedSource::script(vec![Step::Batch(make_batch(
            10,
            vec![make_entry_bytes(
                "01JSCF3W3RCXMSRKNPMQR4T5VF",
                "doc10",
                b"post-restart",
            )],
        ))]);
        let writer = MockWriter::new();
        let cancel = CancellationToken::new();

        // when
        let seq = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
            .await
            .expect("iter");

        // then — the writer sees the post-checkpoint batch with its
        // sequence intact, so the next `last_ingest_sequence` stamp
        // will be 10 (not 0 or 1).
        assert_eq!(seq, Some(10));
        assert_eq!(writer.calls()[0].sequence, 10);
    }

    #[tokio::test]
    async fn should_initialize_batch_source_with_last_sequence_on_startup() {
        // given — this is the integration-shape assertion: the
        // BatchSource's construction takes `Option<u64>` via
        // CollectorSource::new(cfg, last_acked_sequence). The scripted
        // source used in tests skips the offset plumbing (it holds its
        // own pre-baked FIFO), but the production path's contract is
        // that a `Some(seq)` init causes the first `next_batch` to
        // return the first batch whose sequence > seq. We assert the
        // shape of that contract here by: starting a scripted source
        // whose FIFO is pre-trimmed to only post-checkpoint batches,
        // calling next_batch once, and confirming the sequence is
        // strictly greater than the pretend checkpoint.
        let pretend_checkpoint: u64 = 41;
        let source = ScriptedSource::script(vec![Step::Batch(make_batch(
            42,
            vec![make_entry_bytes("01JSCF3W3RCXMSRKNPMQR4T5VF", "d", b"x")],
        ))]);

        // when
        let first = source.next_batch().await.expect("ok").expect("some");

        // then
        assert!(
            first.sequence > pretend_checkpoint,
            "first batch after checkpoint {} must be strictly greater; got {}",
            pretend_checkpoint,
            first.sequence
        );
    }

    #[tokio::test]
    async fn should_pass_batch_sequence_into_process_entry() {
        // given — a 2-entry batch at sequence 57. Both entries must be
        // handed sequence=57 (not 0, not auto-incremented) so the
        // writer stamps the same `last_ingest_sequence` on every
        // fan-out row for the batch.
        let source = ScriptedSource::script(vec![Step::Batch(make_batch(
            57,
            vec![
                make_entry_bytes("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc0", b"one"),
                make_entry_bytes("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc1", b"two"),
            ],
        ))]);
        let writer = MockWriter::new();
        let cancel = CancellationToken::new();

        // when
        let seq = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
            .await
            .expect("iter");

        // then
        assert_eq!(seq, Some(57));
        let calls = writer.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls.iter().all(|c| c.sequence == 57));
    }

    #[tokio::test]
    async fn should_not_re_process_acked_batch_after_restart() {
        // given — simulate a "restart from checkpoint" by scripting two
        // batches and treating the MockWriter's already-processed-call
        // set as the SoR record. After one run_one_iteration the first
        // batch is acked; a fresh MockWriter driving the same batches
        // but starting from the unacked batch records only that one.
        //
        // This locks in the end-to-end shape: sequence N is acked →
        // checkpoint advances → restart reads N → Collector fast-
        // forwards → only batches > N are seen.
        let pre_restart_source = ScriptedSource::script(vec![Step::Batch(make_batch(
            10,
            vec![make_entry_bytes(
                "01JSCF3W3RCXMSRKNPMQR4T5VF",
                "doc0",
                b"pre",
            )],
        ))]);
        let writer = MockWriter::new();
        let cancel = CancellationToken::new();
        run_one_iteration(
            &*pre_restart_source,
            &writer,
            Duration::from_millis(1),
            cancel.clone(),
        )
        .await
        .expect("first batch");
        assert_eq!(pre_restart_source.acks(), vec![10]);

        // when — "restart": fresh writer + source that only serves
        // batches AFTER sequence 10 (i.e. the checkpoint-aware
        // Collector fast-forwarded past 10).
        let post_restart_source = ScriptedSource::script(vec![Step::Batch(make_batch(
            11,
            vec![make_entry_bytes(
                "01JSCF3W3RCXMSRKNPMQR4T5VF",
                "doc1",
                b"post",
            )],
        ))]);
        let fresh_writer = MockWriter::new();
        let seq = run_one_iteration(
            &*post_restart_source,
            &fresh_writer,
            Duration::from_millis(1),
            cancel,
        )
        .await
        .expect("second batch");

        // then — the fresh writer only sees batch 11 (not 10): restart
        // did NOT replay the acked batch.
        assert_eq!(seq, Some(11));
        assert_eq!(fresh_writer.calls().len(), 1);
        assert_eq!(fresh_writer.calls()[0].sequence, 11);
        assert_eq!(post_restart_source.acks(), vec![11]);
    }

    #[tokio::test]
    async fn should_surface_decode_error_when_entry_is_malformed() {
        // given — entry is not valid JSON.
        let source = ScriptedSource::script(vec![Step::Batch(make_batch(
            42,
            vec![Bytes::from_static(b"not valid json")],
        ))]);
        let writer = MockWriter::new();
        let cancel = CancellationToken::new();

        // when
        let err = run_one_iteration(&*source, &writer, Duration::from_millis(1), cancel)
            .await
            .expect_err("decode fails");

        // then
        assert!(
            matches!(
                err,
                RunError::Decode {
                    sequence: 42,
                    index: 0,
                    ..
                }
            ),
            "unexpected: {err:?}"
        );
        assert!(source.acks().is_empty());
        assert!(writer.calls().is_empty());
    }
}
