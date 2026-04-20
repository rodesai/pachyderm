//! Pre-built per-source chunker strategies.
//!
//! The consumer constructs one [`ChunkerBundle`] at startup and hands
//! it into [`Writer`](crate::writer::Writer). Per-entry `process_entry`
//! calls pick the strategy for the entry's [`ChunkSource`] via
//! [`ChunkerBundle::strategy_for`], avoiding the per-entry allocation of
//! a fresh `TokenWindow` (which owns a `CoreBPE` instance).
//!
//! Keeping this in its own module rather than inside `writer.rs` lets
//! tests in `vector_client.rs` reach for the default bundle without
//! pulling the whole writer module.

use recall_chunk::{ChunkStrategy, SingleChunk, TokenWindow, Tokenizer};
use recall_common::ChunkSource;

/// Token-window parameters for `SessionLogChunk`, per `PLAN.md` §3.5.
/// Duplicated here rather than re-exported so this crate owns the knob.
const LOG_MAX_TOKENS: usize = 1000;
const LOG_OVERLAP_TOKENS: usize = 100;

/// Bundle of chunk strategies keyed by [`ChunkSource`]. One instance is
/// built at process start and shared across all entries.
pub struct ChunkerBundle {
    single: SingleChunk,
    log: TokenWindow,
}

impl std::fmt::Debug for ChunkerBundle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChunkerBundle")
            .field("single", &"SingleChunk")
            .field("log", &"TokenWindow(max=1000, overlap=100)")
            .finish()
    }
}

impl ChunkerBundle {
    /// Default bundle matching `recall_chunk::for_source` mappings from
    /// PLAN §3.5. Initializing here costs one `CoreBPE` allocation —
    /// tiktoken-rs decodes its embedded BPE table on first construction.
    #[must_use]
    pub fn new() -> Self {
        Self {
            single: SingleChunk,
            log: TokenWindow {
                max_tokens: LOG_MAX_TOKENS,
                overlap_tokens: LOG_OVERLAP_TOKENS,
                tokenizer: Tokenizer::cl100k(),
            },
        }
    }

    /// Return the strategy to use for `source`. PLAN §3.5: summaries,
    /// prompts, and issues collapse to single-chunk; only session logs
    /// fan out via token-window.
    #[must_use]
    pub fn strategy_for(&self, source: ChunkSource) -> &dyn ChunkStrategy {
        match source {
            ChunkSource::SessionLogChunk => &self.log,
            ChunkSource::SessionSummary | ChunkSource::SessionPrompt | ChunkSource::Issue => {
                &self.single
            }
        }
    }
}

impl Default for ChunkerBundle {
    fn default() -> Self {
        Self::new()
    }
}

/// Convenience constructor — used by `main.rs` + tests that want the
/// default bundle without spelling out `ChunkerBundle::new()`.
#[must_use]
pub fn default_bundle() -> ChunkerBundle {
    ChunkerBundle::new()
}

/// Alias matching the symbol name the task brief uses (`for_source_bundle`).
/// Kept as an alias so both spellings work at call sites during the M2-*
/// rollout without churning imports.
#[must_use]
pub fn for_source_bundle() -> ChunkerBundle {
    ChunkerBundle::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_pick_single_chunk_for_summary_prompt_issue() {
        // given
        let bundle = ChunkerBundle::new();
        let cases = [
            ChunkSource::SessionSummary,
            ChunkSource::SessionPrompt,
            ChunkSource::Issue,
        ];

        for src in cases {
            // when
            let chunks = bundle.strategy_for(src).chunk("tiny body");

            // then
            assert_eq!(
                chunks.len(),
                1,
                "SingleChunk must produce exactly one chunk for {src:?}"
            );
            assert_eq!(chunks[0], "tiny body");
        }
    }

    #[test]
    fn should_pick_token_window_for_session_log() {
        // given — a body that exceeds max_tokens so the strategy fans out.
        use std::fmt::Write as _;
        let bundle = ChunkerBundle::new();
        let body: String = (0..1500u32).fold(String::new(), |mut acc, i| {
            write!(&mut acc, "w{i} ").expect("writing to String is infallible");
            acc
        });

        // when
        let chunks = bundle
            .strategy_for(ChunkSource::SessionLogChunk)
            .chunk(&body);

        // then
        assert!(
            chunks.len() >= 2,
            "TokenWindow on 1500 tokens must fan out to multiple chunks"
        );
    }
}
