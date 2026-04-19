# Worker-3 assignment — M2-2: token-aware chunker

Branch: `recall/chunker`. Task `M2-2` per `PLAN.md` §3.5:

> **Chunking**:
> - `summary.md`, `prompt.md`, issue body → single chunk each.
> - `log.md` → token-aware splitter, ~1000 tokens/chunk, overlap 100.
>   Each chunk inherits session metadata + `chunk_index`.

Deliverables summarized:

1. New `crates/recall-chunk` library (edition 2021, workspace package
   metadata, workspace lints).
2. Extend `recall-common` with shared `Chunk { content, index, source }`
   and `ChunkSource { SessionSummary, SessionPrompt, SessionLogChunk,
   Issue }` so `recall-embed` can consume without a layering inversion.
3. `ChunkStrategy` trait with `SingleChunk` and `TokenWindow`
   implementations, plus a `Tokenizer` enum wrapping `tiktoken-rs`
   `cl100k_base`.
4. `chunk_document(content, source, &dyn ChunkStrategy)` entry point
   returning `Vec<Chunk>` with monotonic indices.
5. `for_source(ChunkSource) -> Box<dyn ChunkStrategy>` defaults per
   `PLAN.md` §3.5.
6. Unit + integration tests; `cargo fmt` + `cargo clippy` + `cargo test`
   green.
7. Session artifact at `.agent-sessions/01JS6K3WR3CHN4TKN6PQRS4XH2/`.

Explicit non-goals: do not touch `recall-embed/`, `cli/`,
`crates/recall-schema/`, `ingestion-service/`, `schemas/`, `compose/`,
`.github/`, `state/`. Do not add feature flags for speculative
tokenizer backends.
