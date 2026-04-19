# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

(none)

## Approved (ready to merge)

- branch `recall/cli-init` @ `ab6f50b` (M0-3 `recall init` subcommand, owner: worker-1) — **APPROVED**
  - Reviewer tick-003: fmt/clippy/test all green; 14 unit + 4 integration +
    2 recall_schema unit + 6 validates_fixtures = 26 tests pass. Git
    subprocess args are hardcoded (`["rev-parse", "--show-toplevel"]` etc.),
    stdout parsed strictly (UTF-8 validated, trimmed, empty rejected). No
    secrets logged. Session `metadata.json` validates via
    `recall_schema::validate_session_metadata_bytes`; `session_id`
    `01JS6K1WR1CAPNMQRSNXY2VF0B` is 26 chars Crockford Base32, no I/L/O/U.
    Scope-fenced: no infra/ / deploy.yml / Pulumi / AWS SDK.
  - No pre-merge edits required.

- branch `recall/embedder-mock` @ `ae6c3ad` (M2-1 Embedder trait + MockEmbedder, owner: worker-2) — **APPROVED-WITH-NOTE**
  - Reviewer tick-003: fmt/clippy/test all green; 5 ingestion-service + 7
    recall_embed unit + 2 embedder_contract + 2 recall_schema + 6
    validates_fixtures = 22 tests pass. Hash+ChaCha recipe, L2-normalization
    with zero-guard, and `EmbedError::EmptyBatch` on empty input all match
    the brief. Session `metadata.json` (`01JS6K2WR2EMBDCRSKN5PNQXY0`, 26
    chars, no I/L/O/U) validates. Scope-fenced.
  - **Orchestrator pre-merge rebase — required:**
    1. Delete `crates/recall-embed/src/chunk.rs`.
    2. In `crates/recall-embed/src/lib.rs`: drop `pub mod chunk;` and the
       `pub use chunk::{Chunk, ChunkSource};` line. Add
       `pub use recall_common::{Chunk, ChunkSource};`.
    3. In `crates/recall-embed/Cargo.toml`: add
       `recall-common = { path = "../recall-common" }` under
       `[dependencies]`.
    4. In `crates/recall-embed/src/embedder.rs` and `src/mock.rs`: change
       `use crate::chunk::{Chunk, ChunkSource};` to
       `use recall_common::{Chunk, ChunkSource};`.
    5. In `crates/recall-embed/src/mock.rs::source_tag`, update the
       byte-string literals from kebab- to snake_case:
       `b"session_summary"` / `b"session_prompt"` /
       `b"session_log_chunk"` / `b"issue"` (issue unchanged). This keeps
       the sha256 seed stable with the new snake_case source-tag convention
       (matching the vector-DB `source_type` filter values named in
       PLAN.md §3.5).
    6. Re-run `cargo fmt && cargo clippy --workspace --all-targets -- -D
       warnings && cargo test --workspace`. Tests remain deterministic on
       the new byte literals — they will still pass, though vector
       outputs naturally change from the kebab-case baseline. No worker
       action required.

- branch `recall/chunker` @ `828e1da` (M2-2 token-aware chunker + recall-common shared types, owner: worker-3) — **APPROVED**
  - Reviewer tick-003: fmt/clippy/test all green; 5 ingestion-service + 12
    recall_chunk unit + 2 recall_chunk integration + 2 recall_schema + 6
    validates_fixtures + 1 doc-test = 28 tests pass. Overlap math verified
    by hand: 8001 tokens at max=1000/overlap=100 → step=900 → window starts
    [0, 900, 1800, 2700, 3600, 4500, 5400, 6300, 7200]; the final window is
    tokens[7200..8001] (end==len → break) for 9 chunks total — matches
    worker-3's claim. The overlap invariant is enforced on the `u32`
    token-ID stream (not decoded bytes), correctly, and verified by the
    integration test's head/tail comparison. Misconfigured `overlap >= max`
    collapses to a single chunk rather than looping. Session
    `metadata.json` (`01JS6K3WR3CHN4TKN6PQRS4XH2`, 26 chars, no I/L/O/U)
    validates. Scope-fenced. This branch is the authoritative location for
    `Chunk` / `ChunkSource` (per `recall-common`) and its snake_case serde
    tags match PLAN.md §3.5 `source_type` values.
  - No pre-merge edits required.

## Needs changes

(none)
