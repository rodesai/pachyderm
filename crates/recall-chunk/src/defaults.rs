//! Default strategy selection per [`ChunkSource`], per `PLAN.md` §3.5.

use recall_common::ChunkSource;

use crate::strategy::{ChunkStrategy, SingleChunk, TokenWindow, Tokenizer};

/// Token-window parameters for `SessionLogChunk`, per `PLAN.md` §3.5.
const LOG_MAX_TOKENS: usize = 1000;
const LOG_OVERLAP_TOKENS: usize = 100;

/// Return the default [`ChunkStrategy`] for a given [`ChunkSource`].
///
/// Mapping from `PLAN.md` §3.5:
/// - Summary / Prompt / Issue → [`SingleChunk`]
/// - `SessionLogChunk` → [`TokenWindow`] with 1000 tokens, 100 overlap
pub fn for_source(source: ChunkSource) -> Box<dyn ChunkStrategy> {
    match source {
        ChunkSource::SessionSummary | ChunkSource::SessionPrompt | ChunkSource::Issue => {
            Box::new(SingleChunk)
        }
        ChunkSource::SessionLogChunk => Box::new(TokenWindow {
            max_tokens: LOG_MAX_TOKENS,
            overlap_tokens: LOG_OVERLAP_TOKENS,
            tokenizer: Tokenizer::cl100k(),
        }),
    }
}
