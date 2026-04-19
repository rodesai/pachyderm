//! [`MockEmbedder`]: deterministic, hash-seeded embedder for tests and
//! Phase-1 compose smoke runs. No network, no secrets, no tokenizer.
//!
//! Per-chunk recipe:
//! 1. `sha256(content || index_le_bytes || source_tag)` → 32-byte seed.
//! 2. Seed a `ChaCha20Rng` with the first 32 bytes.
//! 3. Draw `dimension` `f32` samples uniformly in `[-1.0, 1.0)`.
//! 4. L2-normalize the vector so the mock matches the unit-norm invariant
//!    real embedders maintain (cosine similarity and dot product coincide).

use async_trait::async_trait;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha20Rng;
use sha2::{Digest, Sha256};

use crate::embedder::{EmbedError, Embedder};
use recall_common::{Chunk, ChunkSource};

/// Deterministic, hash-seeded [`Embedder`] used in tests and Phase-1 compose
/// smoke runs. Same input `(content, index, source)` always yields the same
/// vector.
///
/// Not remotely suitable for semantic search — the vectors are random — but
/// perfectly sufficient for exercising the chunker → embedder → vector-DB
/// pipeline end-to-end without hitting a paid API.
#[allow(clippy::module_name_repetitions)] // public name is fixed by PLAN.md §3.5
pub struct MockEmbedder {
    dimension: usize,
}

impl MockEmbedder {
    /// Construct a mock with an explicit vector dimension.
    pub fn new(dimension: usize) -> Self {
        assert!(dimension > 0, "MockEmbedder dimension must be > 0");
        Self { dimension }
    }

    /// Convenience constructor matching the Voyage `voyage-3-large` dim
    /// called out in `PLAN.md` §3.5, so tests and smoke binaries can hold
    /// the same dimensionality they'll see in production.
    pub fn default_1024() -> Self {
        Self::new(1024)
    }
}

/// Source tag chosen here: the `snake_case` serialization bytes of
/// [`ChunkSource`] (matching `PLAN.md` §3.5 `source_type` vector-attribute
/// values and `recall_common`'s `#[serde(rename_all = "snake_case")]`
/// derive). Picked over a `#[repr(u8)]` discriminant because it keeps the
/// hash stable under enum reordering — if someone adds an `IssueComment`
/// variant between `SessionPrompt` and `SessionLogChunk`, the mock's output
/// for existing `SessionLogChunk` chunks doesn't silently change. Cost is
/// negligible (a handful of bytes into sha256).
fn source_tag(source: ChunkSource) -> &'static [u8] {
    match source {
        ChunkSource::SessionSummary => b"session_summary",
        ChunkSource::SessionPrompt => b"session_prompt",
        ChunkSource::SessionLogChunk => b"session_log_chunk",
        ChunkSource::Issue => b"issue",
    }
}

fn embed_one(chunk: &Chunk, dimension: usize) -> Vec<f32> {
    let mut hasher = Sha256::new();
    hasher.update(chunk.content.as_bytes());
    hasher.update(chunk.index.to_le_bytes());
    hasher.update(source_tag(chunk.source));
    let seed: [u8; 32] = hasher.finalize().into();

    let mut rng = ChaCha20Rng::from_seed(seed);
    let mut vec: Vec<f32> = (0..dimension)
        .map(|_| rng.gen_range(-1.0f32..1.0f32))
        .collect();

    // L2-normalize. A zero vector is astronomically unlikely given a
    // ChaCha20 draw of length >= 1, but guard anyway — dividing by zero
    // would give NaNs and that's the kind of bug that's a nightmare to
    // diagnose three layers down at query time.
    let norm_sq: f32 = vec.iter().map(|x| x * x).sum();
    let norm = norm_sq.sqrt();
    if norm > 0.0 {
        for v in &mut vec {
            *v /= norm;
        }
    }
    vec
}

#[async_trait]
impl Embedder for MockEmbedder {
    fn dimension(&self) -> usize {
        self.dimension
    }

    async fn embed_batch(&self, chunks: &[Chunk]) -> Result<Vec<(Chunk, Vec<f32>)>, EmbedError> {
        if chunks.is_empty() {
            return Err(EmbedError::EmptyBatch);
        }
        Ok(chunks
            .iter()
            .map(|c| {
                let v = embed_one(c, self.dimension);
                (c.clone(), v)
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l2_norm(v: &[f32]) -> f32 {
        v.iter().map(|x| x * x).sum::<f32>().sqrt()
    }

    fn cosine(a: &[f32], b: &[f32]) -> f32 {
        // Inputs are already unit-norm here, so cosine is just the dot.
        a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
    }

    #[tokio::test]
    async fn should_produce_vectors_of_configured_dimension() {
        // given
        let cases = [1024usize, 64, 8];

        for dim in cases {
            // when
            let embedder = MockEmbedder::new(dim);
            let chunk = Chunk::new_content("hello", 0, ChunkSource::SessionSummary);
            let out = embedder.embed_batch(&[chunk]).await.expect("ok");

            // then
            assert_eq!(embedder.dimension(), dim);
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].1.len(), dim, "dim={dim} mismatch");
        }
    }

    #[tokio::test]
    async fn should_produce_identical_vectors_for_identical_chunks() {
        // given
        let embedder = MockEmbedder::default_1024();
        let chunk = Chunk::new_content("same payload", 3, ChunkSource::Issue);

        // when
        let a = embedder
            .embed_batch(std::slice::from_ref(&chunk))
            .await
            .unwrap();
        let b = embedder.embed_batch(&[chunk]).await.unwrap();

        // then
        assert_eq!(a[0].1, b[0].1, "deterministic: same input → same vector");
    }

    #[tokio::test]
    async fn should_produce_different_vectors_for_different_content() {
        // given
        let embedder = MockEmbedder::new(128);
        let a = Chunk::new_content("alpha", 0, ChunkSource::SessionSummary);
        let b = Chunk::new_content("beta", 0, ChunkSource::SessionSummary);

        // when
        let out = embedder.embed_batch(&[a, b]).await.unwrap();

        // then
        let cos = cosine(&out[0].1, &out[1].1);
        assert!(
            (cos - 1.0).abs() > 1e-3,
            "distinct content should yield distinct vectors (cos={cos})"
        );
    }

    #[tokio::test]
    async fn should_produce_different_vectors_for_different_source_types() {
        // given
        let embedder = MockEmbedder::new(128);
        let a = Chunk::new_content("same text", 0, ChunkSource::SessionSummary);
        let b = Chunk::new_content("same text", 0, ChunkSource::SessionPrompt);

        // when
        let out = embedder.embed_batch(&[a, b]).await.unwrap();

        // then
        assert_ne!(
            out[0].1, out[1].1,
            "different source tags must fork the hash → different vectors"
        );
    }

    #[tokio::test]
    async fn should_return_unit_norm_vectors() {
        // given
        let embedder = MockEmbedder::new(256);
        let chunks = vec![
            Chunk::new_content("one", 0, ChunkSource::SessionSummary),
            Chunk::new_content("two", 1, ChunkSource::SessionLogChunk),
            Chunk::new_content("three", 2, ChunkSource::Issue),
        ];

        // when
        let out = embedder.embed_batch(&chunks).await.unwrap();

        // then
        for (_, v) in &out {
            let n = l2_norm(v);
            assert!((n - 1.0).abs() < 1e-6, "norm={n} not unit");
        }
    }

    #[tokio::test]
    async fn should_reject_empty_batch() {
        // given
        let embedder = MockEmbedder::default_1024();

        // when
        let err = embedder.embed_batch(&[]).await.unwrap_err();

        // then
        assert!(
            matches!(err, EmbedError::EmptyBatch),
            "expected EmptyBatch, got {err:?}"
        );
    }

    #[tokio::test]
    async fn should_preserve_chunk_pairing() {
        // given
        let embedder = MockEmbedder::new(32);
        let chunks = vec![
            Chunk::new_content("first", 0, ChunkSource::SessionSummary),
            Chunk::new_content("second", 1, ChunkSource::SessionPrompt),
            Chunk::new_content("third", 2, ChunkSource::Issue),
        ];

        // when
        let out = embedder.embed_batch(&chunks).await.unwrap();

        // then
        assert_eq!(out.len(), chunks.len());
        for (i, (chunk, _vec)) in out.iter().enumerate() {
            assert_eq!(chunk, &chunks[i], "chunk {i} not preserved in order");
        }
    }
}
