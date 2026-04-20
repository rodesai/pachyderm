//! Prost-encoded wire types shared with `ingestion-service`.
//!
//! M1-5 scope: the consumer currently decodes per-entry payloads from JSON
//! inline (see [`EntryPayload`]) so the S3 + DDB vertical slice lands without
//! being gated on the still-in-flight M1-3b proto contract. The [`IngestMetadata`]
//! message below mirrors `ingestion-service::ingestor::SessionMetadata` 1:1
//! and is the shape we expect upstream's `Metadata.payload` range to carry
//! once M1-3b lands. When that happens, `CollectorSource` can decode
//! `batch.metadata[*].payload` via `IngestMetadata::decode` and fold those
//! fields into the per-entry [`EntryPayload`].
//!
//! Keeping this as a single prost struct (not generated from a `.proto`)
//! avoids pulling `prost-build` + a protoc dependency into the Phase-1
//! compose stack — the fields are small, stable, and derived by hand.

use bytes::Bytes;
use prost::Message;
use serde::{Deserialize, Serialize};

use recall_schema::SessionMetadata;

/// Per-batch metadata attached via `opendata_ingest::queue::Metadata.payload`.
///
/// Field layout mirrors `ingestion-service::ingestor::SessionMetadata` so
/// the ingest → consumer hop round-trips without re-mapping. `type_` is the
/// protobuf-reserved spelling for the source-type discriminator (PLAN §3.5
/// uses `session` / `issue` today).
#[derive(Clone, PartialEq, Eq, Message)]
pub struct IngestMetadata {
    #[prost(string, tag = "1")]
    pub r#type: String,
    #[prost(string, tag = "2")]
    pub repo: String,
    #[prost(string, tag = "3")]
    pub source_id: String,
    #[prost(string, tag = "4")]
    pub document_id: String,
    #[prost(int64, tag = "5")]
    pub ingestion_time_ms: i64,
}

/// JSON-encoded per-entry payload the M1-5 consumer expects on the wire.
///
/// Each `opendata_ingest::CollectedBatch.entries[i]` deserializes into one
/// of these. Ships session-metadata (already validated at ingest time by
/// `recall-schema`) alongside the raw document bytes + document-id.
///
/// **Why JSON, not prost:** the task brief scopes prost to the per-batch
/// `Metadata.payload` only; per-entry bodies stay JSON so the ingest side
/// can keep writing the raw tarball (what M1-3 ships today) while M1-5
/// lands the consumer-side writer. `raw` is base64 so arbitrary binary
/// bodies round-trip cleanly through `serde_json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryPayload {
    /// Validated session metadata (session.v1.json contract).
    pub session_metadata: SessionMetadata,
    /// Document id assigned at ingest time (ULID).
    pub document_id: String,
    /// Raw document bytes as base64 (standard encoding, no padding stripped).
    pub raw: String,
}

impl EntryPayload {
    /// Decode a batch entry from its wire form.
    ///
    /// # Errors
    /// Returns an error if the bytes are not valid UTF-8 JSON or if the
    /// base64 body fails to decode.
    pub fn decode(bytes: &Bytes) -> Result<(SessionMetadata, String, Bytes), EntryDecodeError> {
        let parsed: Self = serde_json::from_slice(bytes).map_err(EntryDecodeError::Json)?;
        let raw = base64_decode(&parsed.raw).map_err(EntryDecodeError::Base64)?;
        Ok((parsed.session_metadata, parsed.document_id, raw))
    }

    /// Encode an entry into wire form. Used by tests; the production ingest
    /// side (M1-3b + follow-ups) is what actually writes this on the real
    /// path.
    pub fn encode(
        session_metadata: &SessionMetadata,
        document_id: &str,
        raw: &[u8],
    ) -> Result<Bytes, serde_json::Error> {
        let payload = Self {
            session_metadata: session_metadata.clone(),
            document_id: document_id.to_string(),
            raw: base64_encode(raw),
        };
        serde_json::to_vec(&payload).map(Bytes::from)
    }
}

/// Error decoding a batch entry.
#[derive(Debug, thiserror::Error)]
pub enum EntryDecodeError {
    #[error("entry json parse failed: {0}")]
    Json(#[source] serde_json::Error),
    #[error("entry base64 decode failed: {0}")]
    Base64(String),
}

// Minimal base64 codec — avoids pulling a dedicated base64 dep for the one
// use site. Implements standard (RFC 4648) encoding with `=` padding. The
// table is indexed by 6-bit groups; decode honors `=` as a terminator and
// rejects any non-table character.
const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let triple = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(char::from(B64_ALPHABET[((triple >> 18) & 0x3F) as usize]));
        out.push(char::from(B64_ALPHABET[((triple >> 12) & 0x3F) as usize]));
        match chunk.len() {
            1 => {
                out.push('=');
                out.push('=');
            }
            2 => {
                out.push(char::from(B64_ALPHABET[((triple >> 6) & 0x3F) as usize]));
                out.push('=');
            }
            _ => {
                out.push(char::from(B64_ALPHABET[((triple >> 6) & 0x3F) as usize]));
                out.push(char::from(B64_ALPHABET[(triple & 0x3F) as usize]));
            }
        }
    }
    out
}

fn base64_decode(input: &str) -> Result<Bytes, String> {
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err(format!("length {} not a multiple of 4", bytes.len()));
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let mut quad = [0u8; 4];
        let mut pad = 0usize;
        for (i, c) in chunk.iter().enumerate() {
            if *c == b'=' {
                pad += 1;
                quad[i] = 0;
            } else {
                quad[i] = decode_b64_char(*c)
                    .ok_or_else(|| format!("invalid base64 char {:?}", *c as char))?;
            }
        }
        let triple = (u32::from(quad[0]) << 18)
            | (u32::from(quad[1]) << 12)
            | (u32::from(quad[2]) << 6)
            | u32::from(quad[3]);
        out.push(((triple >> 16) & 0xFF) as u8);
        if pad < 2 {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if pad < 1 {
            out.push((triple & 0xFF) as u8);
        }
    }
    Ok(Bytes::from(out))
}

fn decode_b64_char(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> SessionMetadata {
        SessionMetadata {
            session_id: "01JSCF3W3RCXMSRKNPMQR4T5VF".into(),
            schema_version: 1,
            agent: "claude-code".into(),
            model: "claude-opus-4-7".into(),
            started_at: "2026-04-19T22:00:00Z".into(),
            finished_at: None,
            commit_shas: vec![],
            parent_session_id: None,
            repo: "rodesai/pachyderm".into(),
            branch: "main".into(),
            tags: vec!["worker-3".into()],
            ingested: false,
        }
    }

    #[test]
    fn should_round_trip_base64_arbitrary_bytes() {
        // given
        let inputs: &[&[u8]] = &[b"", b"a", b"ab", b"abc", b"abcd", &[0u8, 255, 7, 128]];

        // when/then
        for input in inputs {
            let encoded = base64_encode(input);
            let decoded = base64_decode(&encoded).expect("decode");
            assert_eq!(&decoded[..], *input, "round-trip mismatch for {input:?}");
        }
    }

    #[test]
    fn should_round_trip_entry_payload() {
        // given
        let sm = meta();
        let raw = b"prompt body\n";

        // when
        let bytes = EntryPayload::encode(&sm, "01JSCF3W3RCXMSRKNPMQR4T5VG", raw).expect("encode");
        let (out_sm, out_doc_id, out_raw) = EntryPayload::decode(&bytes).expect("decode");

        // then
        assert_eq!(out_sm, sm);
        assert_eq!(out_doc_id, "01JSCF3W3RCXMSRKNPMQR4T5VG");
        assert_eq!(&out_raw[..], raw);
    }

    #[test]
    fn should_round_trip_ingest_metadata_prost() {
        // given
        let m = IngestMetadata {
            r#type: "session".into(),
            repo: "rodesai/pachyderm".into(),
            source_id: "01JSCF3W3RCXMSRKNPMQR4T5VF".into(),
            document_id: "01JSCF3W3RCXMSRKNPMQR4T5VG".into(),
            ingestion_time_ms: 1_700_000_000_000,
        };

        // when
        let encoded = m.encode_to_vec();
        let decoded = IngestMetadata::decode(encoded.as_slice()).expect("decode");

        // then
        assert_eq!(decoded, m);
    }
}
