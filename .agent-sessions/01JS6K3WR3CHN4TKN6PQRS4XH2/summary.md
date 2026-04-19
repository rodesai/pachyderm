# M2-2 — Token-aware chunker

**Status**: implementation complete; ready for review.
**Branch**: `recall/chunker` (from `945f96a`).

## What shipped

- New `crates/recall-chunk` library implementing `PLAN.md` §3.5:
  single-chunk strategy for summary/prompt/issue bodies, and an
  overlapping token-window strategy for `log.md` at
  `max_tokens=1000`, `overlap_tokens=100`.
- `Chunk` + `ChunkSource` now live in `recall-common` with serde
  derives, so `recall-embed` (on a sibling branch) and any other
  downstream consumer can share the shape without a layering
  inversion. The placeholder `_placeholder()` stub is gone.
- `tiktoken-rs = "0.5"` promoted to workspace dependencies; used via
  a small `Tokenizer::Cl100k(CoreBPE)` enum that exposes `u32`-based
  `encode`/`decode` (matches the shape we'll use downstream).
- 12 unit + 2 integration + 1 doc test, all green. `cargo fmt`,
  `cargo clippy --workspace --all-targets -- -D warnings`, and
  `cargo test --workspace` all clean on rustc 1.82.0.
- `examples/smoke.rs` prints chunk count + first/last chunk length on
  a synthetic 8001-token body (produces 9 chunks as predicted by the
  overlap math).

## Heads-ups

- If Worker-2's `recall-embed` branch lands its own `Chunk` /
  `ChunkSource` before this merges, the Orchestrator resolves the
  divergence by rebasing the embed side onto
  `recall_common::{Chunk, ChunkSource}`. Snake-case serde tags match
  the `source_type` values in `PLAN.md` §3.5.
- No new workspace-member removals. Workspace members now:
  `crates/recall-chunk`, `crates/recall-common`,
  `crates/recall-schema`, `ingestion-service`.
