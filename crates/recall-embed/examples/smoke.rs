//! Phase-1 smoke for `MockEmbedder`.
//!
//! Builds a `MockEmbedder::default_1024()`, embeds a two-chunk batch,
//! prints dimensions + L2 norms, and runs the same batch twice to confirm
//! determinism. Invoked manually as part of the M2-1 checklist; not wired
//! into CI.

use recall_embed::{Chunk, ChunkSource, Embedder, MockEmbedder};

#[tokio::main]
async fn main() {
    let embedder = MockEmbedder::default_1024();
    let chunks = vec![
        Chunk::new_content("hello world", 0, ChunkSource::SessionSummary),
        Chunk::new_content("second chunk", 1, ChunkSource::SessionLogChunk),
    ];

    let out1 = embedder.embed_batch(&chunks).await.expect("embed ok");
    let out2 = embedder.embed_batch(&chunks).await.expect("embed ok");

    println!("dimension: {}", embedder.dimension());
    for (i, (chunk, v)) in out1.iter().enumerate() {
        let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        println!(
            "chunk[{i}] source={:?} index={} len={} norm={norm:.9}",
            chunk.source,
            chunk.index,
            v.len(),
        );
    }

    let deterministic = out1.iter().zip(out2.iter()).all(|((_, a), (_, b))| a == b);
    println!("deterministic(run1 == run2): {deterministic}");
    assert!(deterministic, "MockEmbedder must be deterministic");
}
