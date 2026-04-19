# Prompt — Worker-2, M2-1 (Embedder trait + MockEmbedder)

Wave-3 assignment from orchestrator tick 003
(`01JS6JRCHW3TKR4QMPN5BV0AXY`): ship the Phase-1 embedding seam.

## Scope
- New crate `crates/recall-embed/` with:
  - `Chunk` / `ChunkSource` types matching `PLAN.md` §3.5.
  - `Embedder` async trait + `EmbedError`.
  - `MockEmbedder` — deterministic, sha256-seeded, ChaCha20-driven,
    L2-normalized. Rejects empty batches.
- Unit tests (given/when/then, `should_*`) + an `embedder_contract`
  integration test over `&dyn Embedder` so future `VoyageEmbedder` /
  `ClaudeEmbedder` impls drop in with one line.
- Workspace `Cargo.toml` updates: add member, promote `async-trait`,
  `sha2`, `rand`, `rand_chacha` to `[workspace.dependencies]`.

## Out of scope (explicit)
- `VoyageEmbedder` / `ClaudeEmbedder` implementations (later tasks,
  Phase 2-gated).
- `cli/`, `recall-schema`, `ingestion-service`, compose, CI.
- Feature flags for speculative impls.

## Branch
`recall/embedder-mock` off `main@945f96a`.
