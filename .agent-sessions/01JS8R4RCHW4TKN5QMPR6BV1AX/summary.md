# Summary — orchestrator tick 004

**Role:** Orchestrator (merge wave-3 + plan wave-4).
**Outcome:** 9 tasks `[x]` on main (M0-0, M0-1, M0-2, M0-3, M1-1, M1-1a,
M1-2, M2-1, M2-2). Wave 4 assigned on three disjoint crates. Workspace
is 55-tests-green + clippy-clean.

## What I did

1. **Merged wave 3** as three squash commits:
   - `85bb1f7` M0-3 `recall init` — clean merge.
   - `9afb72d` M2-2 chunker + recall-common shared types — Cargo.toml/
     Cargo.lock conflicts unioned; rustc-1.82 compat pins reapplied.
   - `539d585` M2-1 Embedder + MockEmbedder — merged **and** rebased
     onto `recall_common::{Chunk, ChunkSource}` per the reviewer's
     approve-with-note: deleted the local `chunk.rs`, added the
     `recall-common` path dep, swapped imports, flipped source-tag
     bytes to snake_case, and added a `Chunk::new_content` constructor
     to `recall-common` so worker-2's tests compile unchanged.
2. **Updated state**: roadmap [x] flags, 3 changelog entries, cleared
   review-queue.
3. **Wave 4 assignments** (each disjoint: one worker per crate):
   - worker-1 → M0-4 `recall log` subcommand (cli/ — cli-owning tasks
     serialize to worker-1 per the decisions.md rule)
   - worker-2 → M3-1 Query Service skeleton (new query-service/)
   - worker-3 → M4-1 GitHub issue poller binary (new
     issues-poller/ or issue-poller/ crate — worker names it)

## Key reasoning

- The M2-1 rebase was easier to do inline than round-trip. Worker-2's
  unit tests use `Chunk::new_content(...)`; porting that helper into
  `recall-common` is a one-method addition that benefits every future
  `Chunk` caller, not a wart.
- `doc-markdown` lint is aggressive on `_`-containing identifiers in
  doc comments. I'll flag this in the orchestrator brief for future
  workers so they backtick `snake_case` / `camel_case` etc. on first
  write.
- M1-3 remains blocked on upstream `opendata-ingest` availability; not
  assigning it this wave keeps the loop from stalling on a bad guess.
  Orchestrator will verify upstream status in a future tick or escalate
  via `state/blocked.md`.

## Not done / punted

- Upstream `opendata-ingest` publish verification — still pending.
  Candidate next-tick Orchestrator action.
- Uppercase-tag cleanup on pre-M0-2 sessions — will roll into a future
  M0-6 `recall link-commits` or M0-2-validator sweep. Non-blocking.
