# Summary — M2-1 Embedder trait + MockEmbedder

**Role:** Worker-2, Phase-1 wave-3.
**Outcome:** New `recall-embed` crate shipped with the `Embedder` async
trait, `Chunk` / `ChunkSource` types, and a deterministic `MockEmbedder`.
`cargo {fmt, clippy --workspace --all-targets -- -D warnings, test
--workspace}` all green. 22 tests pass workspace-wide (9 new in
`recall-embed`).

## What I did
1. Scaffolded `crates/recall-embed/` (lib + unit-test module per source
   file + `tests/embedder_contract.rs` + `examples/smoke.rs`).
2. Registered the member in root `Cargo.toml` and promoted
   `async-trait`, `sha2`, `rand`, `rand_chacha` to
   `[workspace.dependencies]`.
3. `Chunk { content, index, source }` with `ChunkSource` serialized
   kebab-case to match the `source_type` filter values in `PLAN.md`
   §3.5's vector-DB attributes block.
4. `Embedder` async trait with `dimension()` and `embed_batch`; errors
   via `EmbedError { Request(#[from] anyhow::Error), EmptyBatch }`.
   Empty-batch is a dedicated variant specifically to fail loud on a
   caller bug, not an invariant.
5. `MockEmbedder`: `sha256(content || index_le || source_tag)` →
   `ChaCha20Rng` → `f32`-uniform draws in `[-1,1)` → L2-normalized
   (guards zero-norm → NaN). Deterministic.

## Key decisions
- **Source tag as kebab-case bytes, not `#[repr(u8)]`.** Hash stability
  under enum-variant reordering matters more than the couple bytes saved.
- **`#[allow(clippy::module_name_repetitions)]` on `ChunkSource` and
  `MockEmbedder`.** Names are fixed by `PLAN.md` §3.5; follows the
  precedent set by `recall-schema::SessionMetadata`.
- **README skipped.** The lib.rs module docs already cover crate
  purpose, swap-impl guidance, and the PLAN.md pointer. A 10-line
  README would duplicate them.
- **`tests/embedder_contract.rs` kept.** It's tiny today but makes the
  unit-norm + pairing invariants CI-enforced for future
  `VoyageEmbedder` / `ClaudeEmbedder` impls rather than
  code-review-enforced. Worth the six lines.

## Smoke
`cargo run -p recall-embed --example smoke` prints
`dim=1024`, per-chunk `len=1024 norm~=0.99999952`, and
`deterministic(run1 == run2): true`.

## Not done / punted
- Nothing: task scope is M2-1 only. `VoyageEmbedder` and
  `ClaudeEmbedder` are deliberately deferred to later tasks per PLAN.md
  and the task brief.
