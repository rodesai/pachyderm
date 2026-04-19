# Session log — M2-2 token-aware chunker

## 2026-04-19T16:02Z — setup
- Checked out `recall/chunker` from main tip `945f96a`.
- Reviewed `PLAN.md` §3.5 and `crates/recall-schema/src/lib.rs`.
- Observed main `Cargo.toml` workspace has `recall-common` (placeholder
  with a `_placeholder()` stub), `recall-schema`, and `ingestion-service`.

## 2026-04-19T16:08Z — shared-types decision
- Chose option (b) from the brief: add `Chunk` and `ChunkSource` to
  `recall-common` rather than duplicating them in `recall-chunk`.
  Reasoning: the surface is small, both `recall-chunk` and the
  forthcoming `recall-embed` need to agree on the shape, and a crate
  called `recall-common` is literally the right home for shared types.
- Dropped the `_placeholder()` stub. The comment in the old lib.rs
  anticipated exactly this ("Remove this crate (or repurpose it) once a
  genuine `recall-common` is needed").
- Added `serde` workspace dep to `recall-common/Cargo.toml` for derives.

## 2026-04-19T16:15Z — tokenizer backend
- Picked `tiktoken-rs = "0.5"` (the brief's preferred option).
- `cl100k_base` is the GPT-4 / text-embedding-3 tokenizer; matches what
  we're likely to call into when we wire a real embedder later. Even if
  we don't, the chunk-count heuristic is close enough for our purposes.
- Promoted `tiktoken-rs = "0.5"` to `[workspace.dependencies]`.
- First build failed because the public API requested `Vec<u32>` but
  `tiktoken-rs` uses `Vec<usize>` internally. Fixed by doing the
  narrowing at the `Tokenizer` boundary (`u32::try_from` on encode,
  `usize::try_from` on decode). `cl100k_base` IDs fit comfortably in
  `u32`, so the cast is lossless.

## 2026-04-19T16:26Z — strategy + chunker
- `SingleChunk` returns `vec![content.to_owned()]`.
- `TokenWindow { max_tokens, overlap_tokens, tokenizer }` walks
  `start..start+max_tokens` with `step = max_tokens - overlap_tokens`.
  Breaks when `end == tokens.len()`, so the last chunk always covers
  the tail. Consecutive chunks share exactly `overlap_tokens` tokens
  on the ID stream.
- Defensive fallback: `max_tokens == 0` or `overlap >= max_tokens`
  collapses to a single chunk rather than looping forever.
- `chunk_document` rejects whitespace-only input with
  `ChunkingError::EmptyContent`. Kept `TokenizerFailed` variant
  reserved for when a future backend has I/O failure modes, but
  `tiktoken-rs` currently cannot produce it.

## 2026-04-19T16:33Z — tests
- 12 unit tests in `lib.rs` covering both `chunker.rs` and
  `strategy.rs`: summary/prompt/issue single-chunk, empty-content
  rejection, monotonic indices, determinism, log-chunk overlap
  boundary-accurate, tail preservation.
- 2 integration tests in `tests/integration.rs` covering a realistic
  multi-kb log body and single-chunk round-trips across all three
  short sources.
- All 15 tests green including the doc test.

## 2026-04-19T16:37Z — lints
- First clippy pass caught: `doc_markdown` on
  "SoR"/"HuggingFace"/"OpenAI" bare words, `module_name_repetitions`
  on `ChunkStrategy` (matches the brief's spec — added an
  `#[allow]`), `format_collect` on `map(|i| format!(...)).collect()`
  in tests. Rewrote with `fold`+`write!` into a `synthetic(...)`
  helper to keep the tests readable.
- `cargo fmt` + `cargo clippy --workspace --all-targets -- -D warnings`
  + `cargo test --workspace` all green.

## 2026-04-19T16:42Z — smoke
- Added `examples/smoke.rs` producing a 3000-iter string (~8001
  `cl100k` tokens) and printing chunk count + first/last lengths.
- Observed: 9 chunks, first 1000 tokens, last 801 tokens
  (8001-1000=7001, ceil(7001/900)+1=9 chunks; final chunk runs
  7200..8001 = 801 tokens). Overlap math matches expectations.

## 2026-04-19T16:44Z — artifact
- Wrote session files here. `session_id` is 26 chars (`echo -n | wc -c`
  confirmed). Planning to validate via
  `recall_schema::validate_session_metadata_bytes` before committing.

## Heads-ups for merge
- If `recall-embed`'s branch has already landed its own `Chunk` /
  `ChunkSource`, the Orchestrator will need to rebase it onto
  `recall_common::{Chunk, ChunkSource}`. The snake_case serde tag
  values on `ChunkSource` (`session_summary` / `session_prompt` /
  `session_log_chunk` / `issue`) match the `source_type` values
  called out in `PLAN.md` §3.5, so the embed side should not need
  schema churn.
- `tiktoken-rs 0.5.9` pulls in `fancy-regex`, `bstr`, `base64 0.21`,
  and `parking_lot`. No network fetch at build time; all ship as
  pure-Rust crates.
