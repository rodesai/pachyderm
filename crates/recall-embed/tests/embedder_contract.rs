//! Contract tests that any [`Embedder`] implementation must satisfy.
//!
//! Run against [`MockEmbedder`] today; future `VoyageEmbedder` /
//! `ClaudeEmbedder` impls should add one block each below that calls
//! `assert_preserves_chunk_pairing` + `assert_unit_norm_vectors` with the
//! real impl. One-line wiring per new backend.

use recall_embed::{Chunk, ChunkSource, Embedder, MockEmbedder};

fn sample_chunks() -> Vec<Chunk> {
    vec![
        Chunk::new_content("alpha content", 0, ChunkSource::SessionSummary),
        Chunk::new_content("beta content", 1, ChunkSource::SessionPrompt),
        Chunk::new_content("gamma content", 2, ChunkSource::SessionLogChunk),
        Chunk::new_content("delta content", 3, ChunkSource::Issue),
    ]
}

async fn assert_preserves_chunk_pairing(e: &dyn Embedder) {
    let chunks = sample_chunks();
    let out = e.embed_batch(&chunks).await.expect("embed ok");
    assert_eq!(out.len(), chunks.len(), "length mismatch");
    for (i, (chunk, vec)) in out.iter().enumerate() {
        assert_eq!(chunk, &chunks[i], "chunk {i} not preserved in order");
        assert_eq!(
            vec.len(),
            e.dimension(),
            "chunk {i} vector length != dimension",
        );
    }
}

async fn assert_unit_norm_vectors(e: &dyn Embedder) {
    let chunks = sample_chunks();
    let out = e.embed_batch(&chunks).await.expect("embed ok");
    for (i, (_, v)) in out.iter().enumerate() {
        let n: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!(
            (n - 1.0).abs() < 1e-6,
            "chunk {i} vector not unit norm (n={n})",
        );
    }
}

#[tokio::test]
async fn mock_embedder_preserves_chunk_pairing() {
    let e = MockEmbedder::default_1024();
    assert_preserves_chunk_pairing(&e).await;
}

#[tokio::test]
async fn mock_embedder_returns_unit_norm_vectors() {
    let e = MockEmbedder::default_1024();
    assert_unit_norm_vectors(&e).await;
}
