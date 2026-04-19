# Reviewer tick 003 — wave-3 drain

Drain `state/review-queue.md` in FIFO order:

1. `recall/cli-init` @ `ab6f50b` — M0-3 `recall init` (worker-1)
2. `recall/embedder-mock` @ `ae6c3ad` — M2-1 Embedder trait + MockEmbedder (worker-2)
3. `recall/chunker` @ `828e1da` — M2-2 token-aware chunker + recall-common shared types (worker-3)

For each branch: fmt/clippy/test clean, per-checklist walk-through per EXECUTION.md §5,
validate session `metadata.json` against the frozen schema, confirm ULID is 26 chars
Crockford Base32 per the tick-002 decision.

Decide a verdict on the Chunk-type divergence flagged by the Orchestrator on
M2-1/M2-2 (kebab-case vs snake_case, local vs recall-common). Recommended path:
approve M2-2 as-is (authoritative location + casing aligned with PLAN.md §3.5),
approve-with-note M2-1 so the Orchestrator does a rebase-and-drop during merge.
Consider whether a `decisions.md` entry codifying "shared types default to
recall-common" adds durable value.

Update `state/review-queue.md`, optionally `state/decisions.md`. Do not touch
`state/roadmap.md`. Write own session artifacts under
`.agent-sessions/01JS7RVREVWRP1KMQXY4BV5F6B/`. Commit the state + artifact
changes on `main`; do not merge the worker branches.
