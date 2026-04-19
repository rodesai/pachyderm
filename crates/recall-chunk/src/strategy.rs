//! Chunking strategies: single-chunk pass-through and token-windowed splitter.
//!
//! The strategy trait returns *content strings only*. Assembly into a
//! [`recall_common::Chunk`] (with `index` and `source`) happens one level up in
//! [`crate::chunker`], so that the same strategy implementation can be reused
//! across different sources without each strategy carrying source metadata.

use tiktoken_rs::{cl100k_base, CoreBPE};

/// A chunking strategy: turn one document body into N content strings.
///
/// Returning `Vec<String>` (rather than `Vec<Chunk>`) keeps strategies
/// independent of chunk indexing and source tagging, which are orchestrator
/// concerns.
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub trait ChunkStrategy {
    /// Produce the ordered list of chunk bodies for `content`. Implementations
    /// must return at least one element for non-empty input; emptiness is
    /// handled one level up in [`crate::chunker::chunk_document`].
    fn chunk(&self, content: &str) -> Vec<String>;
}

/// Pass-through strategy: emits the input as a single chunk.
///
/// Used for `summary.md`, `prompt.md`, and issue bodies per `PLAN.md` §3.5.
#[derive(Debug, Default, Clone, Copy)]
pub struct SingleChunk;

impl ChunkStrategy for SingleChunk {
    fn chunk(&self, content: &str) -> Vec<String> {
        vec![content.to_owned()]
    }
}

/// Token backend wrapper. Currently only the `OpenAI` `cl100k_base` BPE encoder
/// from `tiktoken-rs` is supported — it is a good match for our document
/// distribution and ships as a pure-Rust dependency. If a second backend is
/// ever needed we will widen this enum (no feature flag gating yet per
/// "no speculative abstractions" in `CLAUDE.md`).
pub enum Tokenizer {
    /// `OpenAI` `cl100k_base` BPE (GPT-4 / text-embedding-3 family).
    Cl100k(CoreBPE),
}

impl std::fmt::Debug for Tokenizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cl100k(_) => f.debug_tuple("Cl100k").field(&"<CoreBPE>").finish(),
        }
    }
}

impl Tokenizer {
    /// Construct a `cl100k_base` tokenizer. Panics only if `tiktoken-rs`'s
    /// embedded BPE asset fails to decode — which would be a build-time bug in
    /// the upstream crate, not a runtime input error.
    pub fn cl100k() -> Self {
        Self::Cl100k(cl100k_base().expect("tiktoken-rs cl100k_base must initialize"))
    }

    /// Encode `text` to token IDs.
    ///
    /// The public API uses `u32` (matches `HuggingFace`'s `tokenizers` and
    /// the shape we'll send on the wire); `tiktoken-rs` internally uses
    /// `usize` and we narrow here. Token IDs in `cl100k_base` fit
    /// comfortably in `u32`, so the conversion is lossless.
    pub fn encode(&self, text: &str) -> Vec<u32> {
        match self {
            Self::Cl100k(bpe) => bpe
                .encode_with_special_tokens(text)
                .into_iter()
                .map(|t| u32::try_from(t).expect("cl100k token ids fit in u32"))
                .collect(),
        }
    }

    /// Decode `tokens` back to a `String`. Malformed sequences fall back to
    /// an empty string (lossy rather than surfacing an error — chunker callers
    /// do not have a remediation path).
    pub fn decode(&self, tokens: &[u32]) -> String {
        match self {
            Self::Cl100k(bpe) => bpe
                .decode(
                    tokens
                        .iter()
                        .map(|&t| usize::try_from(t).unwrap())
                        .collect(),
                )
                .unwrap_or_default(),
        }
    }
}

/// Token-aware overlapping window splitter.
///
/// Splits input into windows of at most `max_tokens` tokens, where each
/// window after the first shares exactly `overlap_tokens` tokens with its
/// predecessor. For content shorter than `max_tokens`, emits a single chunk.
///
/// Boundary invariants enforced by [`Self::chunk`]:
/// - `overlap_tokens < max_tokens` (caller contract — violations produce one
///   chunk equal to the full input to avoid infinite loops).
/// - Consecutive windows overlap by exactly `overlap_tokens` tokens (as
///   measured on the `u32` token-ID stream, not the decoded string).
/// - The last window includes the tail of the token stream.
#[derive(Debug)]
pub struct TokenWindow {
    pub max_tokens: usize,
    pub overlap_tokens: usize,
    pub tokenizer: Tokenizer,
}

impl ChunkStrategy for TokenWindow {
    fn chunk(&self, content: &str) -> Vec<String> {
        let tokens = self.tokenizer.encode(content);

        // Defensive: misconfiguration collapses to a single chunk rather than
        // looping forever. The test suite pins the sane-config behavior.
        if self.max_tokens == 0 || self.overlap_tokens >= self.max_tokens {
            return vec![content.to_owned()];
        }

        if tokens.len() <= self.max_tokens {
            return vec![self.tokenizer.decode(&tokens)];
        }

        let step = self.max_tokens - self.overlap_tokens;
        let mut out = Vec::new();
        let mut start = 0usize;

        while start < tokens.len() {
            let end = (start + self.max_tokens).min(tokens.len());
            out.push(self.tokenizer.decode(&tokens[start..end]));
            if end == tokens.len() {
                break;
            }
            start += step;
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    /// Build a synthetic body of `n` whitespace-separated unique tokens. Each
    /// entry is `<prefix><i>` with a trailing space. Implemented via
    /// `fold`+`write!` rather than `map(format!).collect()` to keep
    /// `clippy::format_collect` quiet.
    fn synthetic(prefix: &str, n: usize) -> String {
        (0..n).fold(String::new(), |mut acc, i| {
            write!(&mut acc, "{prefix}{i} ").expect("writing to String is infallible");
            acc
        })
    }

    #[test]
    fn should_return_single_chunk_for_single_strategy() {
        // given
        let strat = SingleChunk;
        let content = "hello world";

        // when
        let chunks = strat.chunk(content);

        // then
        assert_eq!(chunks, vec!["hello world".to_owned()]);
    }

    #[test]
    fn should_preserve_content_on_roundtrip_for_single_strategy() {
        // given
        let strat = SingleChunk;
        let content = "multi\nline\ncontent with unicode: \u{00e9}\u{00e0}";

        // when
        let chunks = strat.chunk(content);

        // then
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0], content);
    }

    #[test]
    fn should_window_log_source_into_overlapping_chunks() {
        // given: construct ~2500 tokens of synthetic content.
        // "word " encodes to ~1 token in cl100k_base; use unique numerics so
        // each token is distinct, which makes overlap math easy to verify.
        let content = synthetic("w", 2500);
        let tok = Tokenizer::cl100k();
        let token_count = tok.encode(&content).len();
        assert!(
            token_count >= 2500,
            "test fixture must produce >= 2500 tokens, got {token_count}"
        );

        let strat = TokenWindow {
            max_tokens: 1000,
            overlap_tokens: 100,
            tokenizer: Tokenizer::cl100k(),
        };

        // when
        let chunks = strat.chunk(&content);

        // then: at 2500 tokens with max=1000 step=900 we get ceil((2500-1000)/900)+1 = 3 chunks
        assert!(
            chunks.len() >= 3,
            "expected at least 3 chunks, got {}",
            chunks.len()
        );

        // And: consecutive chunks share exactly 100 tokens on the encoded stream.
        for pair in chunks.windows(2) {
            let a_tokens = tok.encode(&pair[0]);
            let b_tokens = tok.encode(&pair[1]);
            let overlap_len = 100usize.min(a_tokens.len()).min(b_tokens.len());
            let a_tail = &a_tokens[a_tokens.len() - overlap_len..];
            let b_head = &b_tokens[..overlap_len];
            assert_eq!(
                a_tail, b_head,
                "consecutive chunks must share exactly overlap_tokens tokens"
            );
        }
    }

    #[test]
    fn should_handle_content_smaller_than_max_tokens_as_single_chunk() {
        // given
        let strat = TokenWindow {
            max_tokens: 1000,
            overlap_tokens: 100,
            tokenizer: Tokenizer::cl100k(),
        };
        let content = "tiny little log";

        // when
        let chunks = strat.chunk(content);

        // then
        assert_eq!(chunks.len(), 1);
    }

    #[test]
    fn should_include_tail_tokens_in_final_chunk() {
        // given: exactly enough tokens to force two chunks with a short tail.
        let tok = Tokenizer::cl100k();
        let content = synthetic("t", 1200);
        let all_tokens = tok.encode(&content);

        let strat = TokenWindow {
            max_tokens: 1000,
            overlap_tokens: 100,
            tokenizer: Tokenizer::cl100k(),
        };

        // when
        let chunks = strat.chunk(&content);

        // then: the final chunk's encoding ends with the same tokens the full
        // encoding ends with.
        let last = &chunks[chunks.len() - 1];
        let last_tokens = tok.encode(last);
        let tail_len = last_tokens.len().min(all_tokens.len());
        assert_eq!(
            &last_tokens[last_tokens.len() - tail_len..],
            &all_tokens[all_tokens.len() - tail_len..],
            "final chunk must cover the tail of the token stream"
        );
    }
}
