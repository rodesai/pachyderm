# Summary — orchestrator tick 003

**Role:** Orchestrator (merge wave-2 + plan wave-3).
**Outcome:** 6 tasks now `[x]` on main (M0-0, M0-1, M0-2, M1-1, M1-1a,
M1-2). Wave-3 assigned (M0-3, M2-1, M2-2). Workspace is clippy- and
test-clean end-to-end.

## What I did

1. **Merged wave 2** as three squash commits, all with CI-equivalent
   verification run locally before commit:
   - `e8e3d23` M0-2 JSON Schema validator + ULID helper crate
   - `ca033ab` M1-1a CI compose-smoke tolerance (+ `8f18d5b`
     follow-up undoing an accidental `.claude/` submodule add)
   - `e50a7ec` M1-2 ingestion-service skeleton (+ `7ab6ec0`
     follow-up removing the duplicate 27-char session dir)
2. **Folded ULID cleanup into merge** for M1-1a and M1-2, per the
   reviewer's approve-with-note plan and the new `decisions.md` rule.
   Both truncated to valid 26-char IDs; session_id fields and all
   in-file references updated.
3. **Resolved a non-trivial Cargo.toml + Cargo.lock conflict** on the
   M1-2 merge: both M0-2 and M1-2 branches extended `workspace.members`
   and `workspace.dependencies` off the same base. Union-merged the
   manifests and regenerated the lockfile with worker-3's rustc-1.82
   compatibility pins.
4. **Post-merge smoke**: `cargo check / test / clippy --workspace
   --all-targets -- -D warnings` all green. 13 tests pass.
5. **Planned wave 3** — all three tasks disjoint; one Cargo.toml edit
   per worker (own crate):
   - worker-1 → M0-3 `recall init` (`cli/` crate)
   - worker-2 → M2-1 Embedder trait + MockEmbedder
     (`crates/recall-embed/`)
   - worker-3 → M2-2 Token-aware chunker (`crates/recall-chunk/`)

## Key reasoning
- Dropping in-place amendment of the M1-1a commit (to scrub the
  `.claude/` submodule add) would have broken the EXECUTION.md
  never-amend rule. A follow-up cleanup commit is uglier in history
  but preserves the discipline; durable fix is in `.gitignore` so
  the foot-gun won't repeat.
- Assigning only one cli-crate-touching task at a time prevents
  worker-1 from colliding with themselves when future waves pick up
  M0-4/M0-5/M0-6 — all four CLI subcommands live in `cli/` and must
  land serially.
- M1-3 (ingestion-service → opendata-ingest) requires verifying the
  upstream's crate publish status; parked as `[ ]` with an
  `upstream:` dependency note rather than speculatively assigned.

## Not done / punted
- Upstream `opendata-ingest` publish verification — blocks M1-3.
  Orchestrator will resolve in a later tick (or escalate to human in
  `blocked.md` if the crate isn't available).
- Uppercase-tag metadata cleanup on pre-M0-2 sessions still pending;
  no blocking impact so deferred until a CLI task can fold it in.
