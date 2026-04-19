//! The [`Embedder`] trait — the seam between chunking and vector upsert.

use async_trait::async_trait;
use recall_common::Chunk;

/// Errors returned by an [`Embedder`] implementation.
#[derive(Debug, thiserror::Error)]
pub enum EmbedError {
    /// Wraps anything the concrete impl couldn't recover from (HTTP failure,
    /// auth error, tokenizer blow-up). `#[from] anyhow::Error` keeps real
    /// impls terse — they can `?`-propagate arbitrary errors without a
    /// bespoke variant per failure mode.
    #[error("embedder request failed: {0}")]
    Request(#[from] anyhow::Error),
    /// Empty input batch. Always a caller bug (the consumer loop should
    /// never even call `embed_batch` with nothing), so we fail loud rather
    /// than silently returning `Ok(vec![])` and hiding the upstream
    /// problem.
    #[error("empty batch")]
    EmptyBatch,
}

/// Async, batch-oriented text embedding.
///
/// Implementations: [`crate::mock::MockEmbedder`] today; `VoyageEmbedder` and
/// `ClaudeEmbedder` in later tasks (see `PLAN.md` §3.5). The consumer
/// pipeline holds `Box<dyn Embedder>` so the impl can be swapped at a
/// single construction site.
#[async_trait]
pub trait Embedder: Send + Sync {
    /// Dimensionality of the vectors this embedder returns. Callers use this
    /// to size vector-DB schemas up-front rather than learning the dim from
    /// the first batch.
    fn dimension(&self) -> usize;

    /// Embed a batch of chunks; returns each chunk paired with its vector in
    /// the same order as the input. Callers pass chunks in for
    /// ergonomics — the pipeline already owns them and wants to forward
    /// them straight into the vector-DB upsert with their vectors attached.
    async fn embed_batch(&self, chunks: &[Chunk]) -> Result<Vec<(Chunk, Vec<f32>)>, EmbedError>;
}
