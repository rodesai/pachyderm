//! Smoke test: chunk a synthetic 3000-token string and print invariants.
//!
//! Run with `cargo run --example smoke -p recall-chunk`.

use std::fmt::Write as _;

use recall_chunk::{chunk_document, for_source, Tokenizer};
use recall_common::ChunkSource;

fn main() {
    let mut content = String::new();
    for i in 0..3000 {
        write!(&mut content, "sm{i} ").expect("writing to String is infallible");
    }

    let tok = Tokenizer::cl100k();
    let total_tokens = tok.encode(&content).len();

    let strategy = for_source(ChunkSource::SessionLogChunk);
    let chunks = chunk_document(&content, ChunkSource::SessionLogChunk, &*strategy)
        .expect("non-empty synthetic content");

    println!("input:            {total_tokens} tokens");
    println!("chunk count:      {}", chunks.len());
    println!(
        "first chunk len:  {} chars / {} tokens",
        chunks[0].content.len(),
        tok.encode(&chunks[0].content).len()
    );
    let last = &chunks[chunks.len() - 1];
    println!(
        "last chunk len:   {} chars / {} tokens (index {})",
        last.content.len(),
        tok.encode(&last.content).len(),
        last.index,
    );
    println!(
        "monotonic index:  {}..{}",
        chunks.first().map_or(0, |c| c.index),
        last.index,
    );
}
