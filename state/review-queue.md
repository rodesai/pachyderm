# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/cli-init` @ `ab6f50b` (M0-3 `recall init` subcommand, owner: worker-1)
- branch `recall/embedder-mock` @ `ae6c3ad` (M2-1 Embedder trait + MockEmbedder, owner: worker-2)
  - **Orchestrator merge-time note:** worker-2 defined `Chunk` / `ChunkSource` locally in `recall-embed::chunk`; worker-3's M2-2 branch promotes the same types into `recall-common` (per task brief option (b)). Reviewer should confirm the divergence, and the merge plan is to rebase M2-1 onto `recall_common::{Chunk, ChunkSource}` — i.e. delete `recall-embed/src/chunk.rs`, re-export from `recall-common`, and reconcile the `source_type` serde casing (worker-2 used kebab-case, worker-3 used snake_case; snake_case matches PLAN.md §3.5 `source_type` attribute values).
- branch `recall/chunker` @ `828e1da` (M2-2 token-aware chunker + recall-common shared types, owner: worker-3)

## Approved (ready to merge)

(none)

## Needs changes

(none)
