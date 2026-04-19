//! High-level `chunk_document` entry point.
//!
//! Wraps a [`ChunkStrategy`] with chunk-indexing and source-tagging plus
//! empty-input validation. Callers in `consumer/` (once wired) drive this
//! with the default strategy selected by [`crate::defaults::for_source`].

use recall_common::{Chunk, ChunkSource};
use thiserror::Error;

use crate::strategy::ChunkStrategy;

/// Errors surfaced by [`chunk_document`].
#[derive(Debug, Error)]
pub enum ChunkingError {
    /// Zero-byte (or whitespace-only) input. Callers should treat this as a
    /// validation failure upstream rather than silently dropping chunks.
    #[error("cannot chunk empty content")]
    EmptyContent,
    /// Tokenizer backend failed. Reserved for future backends that may
    /// surface I/O errors (e.g., downloading a `HuggingFace` tokenizer).
    /// `tiktoken-rs` does not currently produce this variant.
    #[error("tokenizer failed: {0}")]
    TokenizerFailed(#[source] anyhow::Error),
}

/// Split `content` into indexed [`Chunk`]s tagged with `source`.
///
/// `strategy` is consulted for the actual split boundaries. `index` on the
/// returned chunks starts at `0` and increments by `1` per chunk regardless
/// of strategy.
pub fn chunk_document(
    content: &str,
    source: ChunkSource,
    strategy: &dyn ChunkStrategy,
) -> Result<Vec<Chunk>, ChunkingError> {
    if content.trim().is_empty() {
        return Err(ChunkingError::EmptyContent);
    }

    let bodies = strategy.chunk(content);

    Ok(bodies
        .into_iter()
        .enumerate()
        .map(|(index, content)| Chunk {
            content,
            index,
            source,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;
    use crate::defaults::for_source;
    use crate::strategy::SingleChunk;

    /// Build a synthetic body of `n` whitespace-separated unique tokens.
    fn synthetic(prefix: &str, n: usize) -> String {
        (0..n).fold(String::new(), |mut acc, i| {
            write!(&mut acc, "{prefix}{i} ").expect("writing to String is infallible");
            acc
        })
    }

    #[test]
    fn should_return_single_chunk_for_summary_source() {
        // given
        let strat = for_source(ChunkSource::SessionSummary);

        // when
        let chunks =
            chunk_document("short summary body", ChunkSource::SessionSummary, &*strat).unwrap();

        // then
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].index, 0);
        assert_eq!(chunks[0].source, ChunkSource::SessionSummary);
        assert_eq!(chunks[0].content, "short summary body");
    }

    #[test]
    fn should_return_single_chunk_for_prompt_source() {
        // given
        let strat = for_source(ChunkSource::SessionPrompt);

        // when
        let chunks =
            chunk_document("the initial prompt", ChunkSource::SessionPrompt, &*strat).unwrap();

        // then
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].source, ChunkSource::SessionPrompt);
    }

    #[test]
    fn should_return_single_chunk_for_issue_source() {
        // given
        let strat = for_source(ChunkSource::Issue);

        // when
        let chunks = chunk_document("an issue body", ChunkSource::Issue, &*strat).unwrap();

        // then
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].source, ChunkSource::Issue);
    }

    #[test]
    fn should_assign_monotonic_indices_starting_at_zero() {
        // given: a synthetic multi-chunk splitter via TokenWindow default for logs.
        let strat = for_source(ChunkSource::SessionLogChunk);
        let content = synthetic("w", 2500);

        // when
        let chunks = chunk_document(&content, ChunkSource::SessionLogChunk, &*strat).unwrap();

        // then
        assert!(chunks.len() >= 2);
        for (i, c) in chunks.iter().enumerate() {
            assert_eq!(c.index, i, "index must start at 0 and increment by 1");
            assert_eq!(c.source, ChunkSource::SessionLogChunk);
        }
    }

    #[test]
    fn should_reject_empty_content() {
        // given
        let strat = SingleChunk;

        // when
        let err = chunk_document("   \n\t", ChunkSource::SessionSummary, &strat).unwrap_err();

        // then
        assert!(matches!(err, ChunkingError::EmptyContent));
    }

    #[test]
    fn should_produce_deterministic_chunks() {
        // given
        let content = synthetic("d", 2500);
        let strat_a = for_source(ChunkSource::SessionLogChunk);
        let strat_b = for_source(ChunkSource::SessionLogChunk);

        // when
        let a = chunk_document(&content, ChunkSource::SessionLogChunk, &*strat_a).unwrap();
        let b = chunk_document(&content, ChunkSource::SessionLogChunk, &*strat_b).unwrap();

        // then
        assert_eq!(a, b, "same input must yield byte-identical chunks");
    }

    #[test]
    fn should_handle_content_smaller_than_max_tokens_as_single_chunk() {
        // given
        let strat = for_source(ChunkSource::SessionLogChunk);

        // when
        let chunks =
            chunk_document("tiny log body", ChunkSource::SessionLogChunk, &*strat).unwrap();

        // then
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].index, 0);
    }
}
