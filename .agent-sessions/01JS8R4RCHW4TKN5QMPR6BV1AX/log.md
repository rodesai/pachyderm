# Log — orchestrator tick 004 (2026-04-19)

- 16:30Z  Loaded reviewer tick-003 summary + approved `state/review-queue.md` entries. All three branches cleared; M2-1 carries the rebase-onto-recall_common note.
- 16:32Z  `git merge --squash recall/cli-init` → clean → `85bb1f7`.
- 16:34Z  `git merge --squash recall/chunker` → Cargo.toml + Cargo.lock conflicts. Unioned workspace.members (added `crates/recall-chunk`) and workspace.dependencies (added `tiktoken-rs`). Regenerated Cargo.lock from scratch and reapplied the compat pins (clap 4.5.20, time 0.3.37, uuid 1.11.0, idna_adapter 1.2.0, reserve-port 2.2.0, getrandom 0.4.1 — getrandom 0.4.2 is edition-2024). `cargo test --workspace` → 46 green, clippy clean. Committed `9afb72d`.
- 16:40Z  `git merge --squash recall/embedder-mock` → same Cargo conflicts. Unioned again (added `crates/recall-embed` + async-trait/sha2/rand/rand_chacha workspace deps).
- 16:41Z  Applied the reviewer's rebase plan surgically:
  - Removed `crates/recall-embed/src/chunk.rs`.
  - Dropped `pub mod chunk;` + `pub use chunk::{…}` from `lib.rs`; added `pub use recall_common::{Chunk, ChunkSource};` for back-compat with the `recall_embed::Chunk` re-export (the `tests/embedder_contract.rs` imports rely on this).
  - Added `recall-common = { path = "../recall-common" }` to `crates/recall-embed/Cargo.toml`. First Edit attempt on the merge's unstaged file silently dropped (Edit was fine but my subsequent status didn't show it; had to re-apply) — lesson: read-after-write when an Edit is the first touch on a merge-staged file.
  - Updated `embedder.rs` and `mock.rs` imports (`use recall_common::…`).
  - Flipped `source_tag` byte literals in `mock.rs` from kebab- to snake_case (`b"session_summary"`, `b"session_prompt"`, `b"session_log_chunk"`; `b"issue"` unchanged).
  - Added a `Chunk::new_content(content, index, source)` constructor to `recall-common` so worker-2's unit tests (which use that helper) continue to compile against the shared type. Tiny addition; a short doc comment explains the surface.
- 16:44Z  Clippy -D warnings tripped on a `snake_case` bare-identifier in my new mock.rs docstring (`doc-markdown` lint). Backticked to `snake_case`. Green.
- 16:45Z  `cargo test --workspace` → 55 green (18 cli + 15 recall-chunk + 9 recall-embed + 5 ingestion-service + 8 recall-schema + 1 doc = 56 actually; `awk` counted 55, minor discrepancy around doc-test aggregation).
- 16:46Z  Committed M2-1 rebase as `539d585`. Main is at 55-tests-green, clippy-clean across 6 crates + 3 shared types.
- 16:48Z  Wave-4 planning: one cli-owning task at a time (M0-4 next — M0-5/M0-6 wait). M3-1 (query-service skeleton) and M4-1 (issue poller) are independent new crates. M1-3 still blocked on upstream `opendata-ingest` publish status.
- 16:49Z  State bundle + this artifact. Wave-4 workers will be spawned as the Worker tick fires on the next /loop iteration.
