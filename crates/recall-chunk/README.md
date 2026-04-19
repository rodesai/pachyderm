# recall-chunk

Token-aware chunking for Recall documents. See `PLAN.md` §3.5 for the
specification this crate implements.

## What it does

Given a document body and a [`ChunkSource`](../recall-common/src/lib.rs),
produce an ordered sequence of `Chunk`s ready to hand to the embedder:

| Source | Default strategy | Params |
|---|---|---|
| `SessionSummary` | single chunk | — |
| `SessionPrompt` | single chunk | — |
| `Issue` | single chunk | — |
| `SessionLogChunk` | token window | `max_tokens=1000`, `overlap_tokens=100` |

The token window is computed against `tiktoken-rs` `cl100k_base` BPE.
Consecutive log chunks share exactly `overlap_tokens` tokens on the
encoded-ID stream.

## Usage

```rust
use recall_chunk::{chunk_document, for_source};
use recall_common::ChunkSource;

let strategy = for_source(ChunkSource::SessionLogChunk);
let chunks = chunk_document(log_body, ChunkSource::SessionLogChunk, &*strategy)?;
```

Run `cargo run --example smoke -p recall-chunk` to see chunker output on a
3000-token synthetic log.

## Shared types

`Chunk` and `ChunkSource` live in `recall-common` (not in this crate) so
`recall-embed` and downstream consumers can agree on the shape without a
layering inversion.
