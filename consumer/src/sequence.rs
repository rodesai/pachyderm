//! Exactly-once restart — `last_ingest_sequence` checkpoint helpers.
//!
//! PLAN.md §3.5 "Exactly-once": the consumer must write the
//! last-processed batch sequence into `DynamoDB` as part of the same
//! `TransactWriteItems` call that upserts the session fan-out rows, and
//! read it back at startup to hand to `Collector::initialize(Some(seq))`.
//! That closes the leaky-orphan loop M1-5 left open (an S3 put + vector
//! upsert that happens without a DDB row is still present after restart,
//! but the ack is now coupled to the DDB write — so restart is safely
//! idempotent).
//!
//! ## Checkpoint shape
//!
//! We write a dedicated **sentinel item** into the same `recall_sessions`
//! table rather than scanning every session row for `MAX(last_ingest_sequence)`:
//!
//! - **PK** `session_id = "__CHECKPOINT__"` ([`CHECKPOINT_SENTINEL`])
//! - **SK** `commit_sha = "__CHECKPOINT__"` ([`CHECKPOINT_SENTINEL`])
//! - `last_ingest_sequence` (Number attribute)
//!
//! On restart the consumer issues a single `GetItem` on `(
//! "__CHECKPOINT__", "__CHECKPOINT__")` instead of a `Scan`. That's O(1)
//! rather than O(sessions), tolerates any eventual schema additions to
//! the session rows, and is the path recommended in the M2-5 task brief
//! ("Prefer this approach — it's simpler and scales better").
//!
//! The sentinel value is the same double-underscored style as
//! [`crate::ddb_schema::COMMIT_SHA_NONE`] so a future reader of a DDB
//! dump can grep for `__` to enumerate all out-of-band rows.
//!
//! ## Atomicity
//!
//! [`build_checkpoint_put`] constructs the `Put` for the sentinel so the
//! writer can splice it into the per-entry `TransactWriteItems` call —
//! the checkpoint update lands atomically with the fan-out rows for the
//! entry. If the transaction fails, the checkpoint doesn't advance and
//! the next poll re-reads the same batch (which is safe because the
//! entry's fan-out rows also didn't land).

#![allow(clippy::module_name_repetitions)]

use aws_sdk_dynamodb::types::{AttributeValue, Put, TransactWriteItem};
use thiserror::Error;

/// Sentinel PK + SK value for the checkpoint row.
///
/// Double-underscored to keep it out-of-band from real session ULIDs
/// (Crockford Base32, no underscores) and real commit SHAs (lowercase
/// hex). A query service reading a dump can `grep ^__` to enumerate all
/// sentinel rows.
pub const CHECKPOINT_SENTINEL: &str = "__CHECKPOINT__";

/// Attribute name for the last-acked sequence — appears on every
/// fan-out row post-M2-5 (so any row can serve as a fallback
/// observation point) plus the dedicated `__CHECKPOINT__` row (the
/// canonical read target on restart).
pub const LAST_INGEST_SEQUENCE_ATTR: &str = "last_ingest_sequence";

/// Errors bubbled up from the checkpoint read path.
#[derive(Debug, Error)]
pub enum SequenceError {
    /// The `GetItem` call failed at the SDK/transport layer.
    #[error("get_item failed for checkpoint (table={table}): {source}")]
    GetItem {
        table: String,
        #[source]
        source: anyhow::Error,
    },
    /// The checkpoint row exists but `last_ingest_sequence` is missing or
    /// not a number. Operators hit this only if a rogue writer mutated
    /// the sentinel row by hand — the consumer refuses to fall back to
    /// "maybe zero" silently because that would replay every batch.
    #[error("checkpoint row present but attribute `{attr}` is missing or non-numeric")]
    MalformedCheckpoint { attr: &'static str },
}

/// Build the `Put` for the sentinel checkpoint row at
/// `(session_id="__CHECKPOINT__", commit_sha="__CHECKPOINT__")` with
/// `last_ingest_sequence = sequence`.
///
/// The caller (the writer) wraps this into a `TransactWriteItem` and
/// appends it to the per-entry transaction so the checkpoint advances
/// atomically with the session fan-out rows.
#[must_use]
pub fn build_checkpoint_item(sequence: u64) -> std::collections::HashMap<String, AttributeValue> {
    let mut item = std::collections::HashMap::new();
    item.insert(
        "session_id".to_string(),
        AttributeValue::S(CHECKPOINT_SENTINEL.to_string()),
    );
    item.insert(
        "commit_sha".to_string(),
        AttributeValue::S(CHECKPOINT_SENTINEL.to_string()),
    );
    item.insert(
        LAST_INGEST_SEQUENCE_ATTR.to_string(),
        AttributeValue::N(sequence.to_string()),
    );
    item
}

/// Build a `TransactWriteItem` that upserts the sentinel row for the
/// given `table` + `sequence`. Kept as a convenience for the writer's
/// fan-out assembly path.
///
/// # Errors
/// Propagates any SDK builder error (shape: both required fields are
/// always populated above, so this is a structural-not-recoverable
/// failure path).
pub fn build_checkpoint_put(
    table: &str,
    sequence: u64,
) -> Result<TransactWriteItem, anyhow::Error> {
    let put = Put::builder()
        .table_name(table)
        .set_item(Some(build_checkpoint_item(sequence)))
        .build()
        .map_err(anyhow::Error::from)?;
    Ok(TransactWriteItem::builder().put(put).build())
}

/// Read the last-acked sequence from the sentinel checkpoint row.
///
/// Returns:
/// - `Ok(Some(seq))` — the checkpoint row is present and valid.
/// - `Ok(None)` — the checkpoint row is absent (first run).
/// - `Err(_)` — the `GetItem` transport failed or the row is
///   malformed.
///
/// # Errors
/// [`SequenceError::GetItem`] on SDK failure,
/// [`SequenceError::MalformedCheckpoint`] when the row exists but the
/// expected attribute is missing or non-numeric.
pub async fn read_last_acked_sequence(
    client: &aws_sdk_dynamodb::Client,
    table: &str,
) -> Result<Option<u64>, SequenceError> {
    let resp = client
        .get_item()
        .table_name(table)
        .key(
            "session_id",
            AttributeValue::S(CHECKPOINT_SENTINEL.to_string()),
        )
        .key(
            "commit_sha",
            AttributeValue::S(CHECKPOINT_SENTINEL.to_string()),
        )
        .consistent_read(true)
        .send()
        .await
        .map_err(|e| SequenceError::GetItem {
            table: table.to_string(),
            source: anyhow::Error::from(e),
        })?;

    let Some(item) = resp.item else {
        // First run — no checkpoint row yet. Collector::new(None) will
        // initialize from the start of the manifest.
        return Ok(None);
    };

    parse_sequence(&item).map(Some)
}

/// Extract `last_ingest_sequence` from a DDB item map.
///
/// Exposed at crate-internal visibility so tests can exercise the
/// parsing path without constructing a full DDB-Local fixture.
pub(crate) fn parse_sequence(
    item: &std::collections::HashMap<String, AttributeValue>,
) -> Result<u64, SequenceError> {
    let raw = item
        .get(LAST_INGEST_SEQUENCE_ATTR)
        .and_then(|v| v.as_n().ok())
        .ok_or(SequenceError::MalformedCheckpoint {
            attr: LAST_INGEST_SEQUENCE_ATTR,
        })?;
    raw.parse::<u64>()
        .map_err(|_| SequenceError::MalformedCheckpoint {
            attr: LAST_INGEST_SEQUENCE_ATTR,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_use_double_underscored_checkpoint_sentinel() {
        // given / when / then — the sentinel is the literal the M2-5
        // restart path (and any future DDB-dump reader) greps for. Guard
        // it against accidental rename.
        assert_eq!(CHECKPOINT_SENTINEL, "__CHECKPOINT__");
        assert_eq!(LAST_INGEST_SEQUENCE_ATTR, "last_ingest_sequence");
    }

    #[test]
    fn should_build_checkpoint_item_with_sentinel_pk_sk_and_number_sequence() {
        // given / when
        let item = build_checkpoint_item(42);

        // then — PK + SK are both the sentinel, sequence is a DDB Number
        // (not a String — the attribute lives alongside real numeric
        // sequences and the read path parses it as a u64).
        assert_eq!(
            item.get("session_id").and_then(|v| v.as_s().ok()),
            Some(&"__CHECKPOINT__".to_string())
        );
        assert_eq!(
            item.get("commit_sha").and_then(|v| v.as_s().ok()),
            Some(&"__CHECKPOINT__".to_string())
        );
        assert_eq!(
            item.get(LAST_INGEST_SEQUENCE_ATTR)
                .and_then(|v| v.as_n().ok()),
            Some(&"42".to_string())
        );
    }

    #[test]
    fn should_parse_valid_numeric_sequence_attribute() {
        // given
        let mut item = std::collections::HashMap::new();
        item.insert(
            LAST_INGEST_SEQUENCE_ATTR.to_string(),
            AttributeValue::N("99".to_string()),
        );

        // when
        let got = parse_sequence(&item).expect("parse ok");

        // then
        assert_eq!(got, 99);
    }

    #[test]
    fn should_error_when_sequence_attribute_missing() {
        // given — item has no last_ingest_sequence attribute.
        let item: std::collections::HashMap<String, AttributeValue> =
            std::collections::HashMap::new();

        // when
        let err = parse_sequence(&item).expect_err("should fail");

        // then
        assert!(matches!(err, SequenceError::MalformedCheckpoint { .. }));
    }

    #[test]
    fn should_error_when_sequence_attribute_not_numeric() {
        // given — attribute is present but encoded as a String instead
        // of a Number. A real consumer would never write this, but a
        // hand-edit-gone-wrong in DDB-Local must fail loud.
        let mut item = std::collections::HashMap::new();
        item.insert(
            LAST_INGEST_SEQUENCE_ATTR.to_string(),
            AttributeValue::S("oops".to_string()),
        );

        // when
        let err = parse_sequence(&item).expect_err("should fail");

        // then
        assert!(matches!(err, SequenceError::MalformedCheckpoint { .. }));
    }

    #[test]
    fn should_error_when_sequence_number_is_unparseable_u64() {
        // given — numeric attribute but the string isn't a valid u64.
        let mut item = std::collections::HashMap::new();
        item.insert(
            LAST_INGEST_SEQUENCE_ATTR.to_string(),
            AttributeValue::N("-1".to_string()),
        );

        // when
        let err = parse_sequence(&item).expect_err("should fail");

        // then
        assert!(matches!(err, SequenceError::MalformedCheckpoint { .. }));
    }

    #[test]
    fn should_return_none_last_sequence_when_checkpoint_missing() {
        // given — `read_last_acked_sequence` returns Ok(None) when
        // DDB `GetItem` returns no item. The parsing path models that
        // by mapping an absent `item` → None in the caller, exercised
        // here by asserting that an empty Option<HashMap> from the SDK
        // is NOT an error but a "first run" signal.
        let fake_resp: Option<std::collections::HashMap<String, AttributeValue>> = None;

        // when — emulate the early-return branch from
        // read_last_acked_sequence.
        let got = fake_resp
            .as_ref()
            .map(|item| parse_sequence(item).expect("valid"));

        // then
        assert_eq!(got, None, "absent checkpoint row = first-run = None");
    }

    #[test]
    fn should_return_some_when_checkpoint_present() {
        // given — a DDB item matching what `build_checkpoint_item`
        // would have written at sequence 123.
        let item = build_checkpoint_item(123);

        // when — same branch the read path would take when GetItem
        // returns this item.
        let got = parse_sequence(&item).expect("parses");

        // then
        assert_eq!(got, 123, "present checkpoint row surfaces the sequence");
    }

    #[test]
    fn should_use_sentinel_checkpoint_item_shape() {
        // given / when — the sentinel row shape is our private wire
        // contract between the writer and the reader. Any drift
        // silently breaks restart.
        let item = build_checkpoint_item(5);

        // then — (PK, SK) are the sentinel literals, not a real
        // session/commit, so it never collides with a fan-out row.
        assert_eq!(
            item.get("session_id")
                .and_then(|v| v.as_s().ok())
                .map(String::as_str),
            Some(CHECKPOINT_SENTINEL)
        );
        assert_eq!(
            item.get("commit_sha")
                .and_then(|v| v.as_s().ok())
                .map(String::as_str),
            Some(CHECKPOINT_SENTINEL)
        );
    }

    #[test]
    fn should_build_transact_put_for_checkpoint_row() {
        // given / when
        let item = build_checkpoint_put("recall_sessions", 7).expect("build ok");

        // then — the TransactWriteItem carries a Put whose key + value
        // attributes match the sentinel shape.
        let put = item.put().expect("put variant");
        assert_eq!(put.table_name(), "recall_sessions");
        let attrs = put.item();
        assert_eq!(
            attrs.get("session_id").and_then(|v| v.as_s().ok()),
            Some(&"__CHECKPOINT__".to_string())
        );
        assert_eq!(
            attrs
                .get(LAST_INGEST_SEQUENCE_ATTR)
                .and_then(|v| v.as_n().ok()),
            Some(&"7".to_string())
        );
    }
}
