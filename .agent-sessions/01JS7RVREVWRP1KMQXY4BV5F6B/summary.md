# Reviewer tick 003 — summary

Drained three wave-3 PRs in FIFO order.

## Per-branch verdicts

- **`recall/cli-init` @ `ab6f50b` (M0-3, worker-1) — APPROVED.**
  `recall init` scaffold is tight: env+git reads isolated in
  `commands/init.rs`, pure builder `session::create`, re-validates the
  serialized metadata against `recall-schema` before any filesystem
  write. Git probes use hardcoded `std::process::Command` args (no
  shell), parse stdout strictly (UTF-8-validate, trim, reject empty).
  26 tests green (14 unit + 4 integration + 6 recall_schema fixture +
  2 ULID unit). metadata.json validates.

- **`recall/embedder-mock` @ `ae6c3ad` (M2-1, worker-2) —
  APPROVED-WITH-NOTE.** Core implementation is solid:
  sha256(content||index_le_bytes||source_tag) → ChaCha20Rng →
  gen_range(-1.0..1.0) → L2-normalize (with zero-guard). Empty-batch
  returns EmbedError::EmptyBatch. 22 tests green. Merge-note for
  Orchestrator: worker-2 defined Chunk/ChunkSource locally in
  recall-embed::chunk with kebab-case serde tags; M2-2 puts the
  authoritative types in recall-common with snake_case (matches
  PLAN.md §3.5 source_type values). Pre-merge cleanup: delete
  recall-embed/src/chunk.rs, re-export recall_common::{Chunk,
  ChunkSource} from recall-embed/src/lib.rs, update
  mock::source_tag byte literals from kebab- to snake_case.
  Round-trip to the worker not warranted (same logic as tick-002 ULID
  policy).

- **`recall/chunker` @ `828e1da` (M2-2, worker-3) — APPROVED.** The
  authoritative Chunk/ChunkSource location. Chunking math verified
  by hand: 8001 tokens / max=1000 / overlap=100 / step=900 → window
  starts 0, 900, 1800, 2700, 3600, 4500, 5400, 6300, 7200; last window
  is tokens[7200..8001] (end==len → break). 9 chunks total,
  consistent with worker-3's claim. Overlap invariant holds on the
  u32 token-ID stream (checked by the integration test's head/tail
  comparison). Defensive fallback to a single chunk on misconfigured
  overlap >= max prevents infinite loops. 28 tests green.
  metadata.json validates.

## Chunk-type divergence verdict

Structural divergence between M2-1 and M2-2 does NOT block either PR.
M2-2 is the authoritative home (recall-common, snake_case serde —
matches PLAN.md §3.5). M2-1's fix is a mechanical Orchestrator rebase
at merge time, not a worker round-trip. Added a new decisions.md
entry codifying "shared types default to recall-common; snake_case is
canonical" so future overlapping ticks do not re-litigate this.

## Notes

- All three worker branches confirmed scope-fenced: no infra/, no
  deploy.yml, no Pulumi, no AWS SDK.
- All three branches' metadata.json validate against the frozen
  schema via recall_schema::validate_session_metadata_bytes.
- Reused existing locked worktrees under .claude/worktrees/agent-*
  rather than creating fresh /tmp/review-* copies. Nothing was left
  behind — the worktrees remain as-is, main's worktree stayed clean
  throughout.
- Orchestrator still owns post-merge roadmap.md / changelog.md
  updates as documented in EXECUTION.md §3.
