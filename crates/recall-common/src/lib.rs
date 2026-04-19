//! Shared types used across Recall crates.
//!
//! Currently hosts the [`Chunk`] / [`ChunkSource`] pair consumed by the chunking
//! and embedding pipelines. These types live here (rather than inside
//! `recall-chunk` or `recall-embed`) to avoid a layering inversion: embedding
//! depends on chunking, not the other way around, and both need to agree on the
//! same shape. See `PLAN.md` §3.5 for the chunking specification that this
//! structure serves.

use serde::{Deserialize, Serialize};

/// One indexed unit of content produced by the chunker and consumed by the
/// embedder / vector writer.
///
/// A `Chunk`'s `index` is monotonically assigned by `recall_chunk::chunk_document`
/// starting at `0`. The `source` tag is copied onto every chunk that originated
/// from the same logical document so downstream consumers (vector attributes,
/// `SoR` rows) can filter without re-parsing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chunk {
    /// UTF-8 chunk body. For `SingleChunk` strategies this is the input verbatim;
    /// for token-window strategies it is the tokenizer's decode of a window of
    /// token IDs — which may not be byte-for-byte equal to a slice of the input.
    pub content: String,
    /// Zero-based position within the chunk sequence produced from a single document.
    pub index: usize,
    /// Where this chunk came from; drives default chunking strategy selection and
    /// is copied verbatim onto vector-DB attributes as `source_type`.
    pub source: ChunkSource,
}

impl Chunk {
    /// Construct a chunk from its three components. Keeps call sites tight
    /// without exposing mutable field access.
    pub fn new_content(content: impl Into<String>, index: usize, source: ChunkSource) -> Self {
        Self {
            content: content.into(),
            index,
            source,
        }
    }
}

/// Categorizes the document this chunk came from. Maps 1:1 to the
/// `source_type` vector-attribute values called out in `PLAN.md` §3.5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChunkSource {
    /// `summary.md` — short; single chunk.
    SessionSummary,
    /// `prompt.md` — short; single chunk.
    SessionPrompt,
    /// One window within a token-split `log.md`.
    SessionLogChunk,
    /// Issue body (and comments, merged upstream of chunking); single chunk.
    Issue,
}
