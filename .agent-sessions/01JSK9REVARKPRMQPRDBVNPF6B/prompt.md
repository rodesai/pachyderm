# Reviewer tick 019 — M5-2 + M5-3 (Phase 1 exit-gate review)

Final Phase 1 review wave. Two branches in the queue:

1. `recall/claude-md-query-kickoff` @ `61f776f` (M5-2, worker-1) — doc-only
   replacement of the M5-1 placeholder with a 30-line `recall query`
   kickoff subsection in CLAUDE.md. All documented flags verified
   against `cli/src/commands/query.rs`.

2. `recall/compose-smoke-e2e` @ `1efa1ec` (M5-3, worker-2) — Phase 1
   exit-gate harness. Extends `compose-smoke` with steps 7-9:
   vector-upsert poll + `recall query --json` subprocess +
   `recall query --commits <sha>` subprocess. CI yaml gets a
   `vector_preflight` step that sets `COMPOSE_SMOKE_SKIP_VECTOR_ASSERTIONS`
   when the upstream opendata-vector image is unpublished. +10 unit tests
   (382 → 392). Opens M5-3a follow-up (Consumer doesn't stamp `repo`
   on vector attrs while query-service filters on it).

Gates per EXECUTION.md §5: fmt + clippy -D warnings + `cargo test --workspace`
in detached worktrees under `/tmp/review-m5-{2,3}`. Leave main clean, do
NOT merge. Report per-branch verdict + rationale.

Final-wave reviewer-special: per EXECUTION.md §7, after both merge +
M5-3a resolves, Orchestrator opens a Phase 2 handoff PR. Note anything
the handoff author should be aware of for their loop's initial decisions.

Update `state/review-queue.md` per verdict; do NOT touch
`state/roadmap.md` / `state/blocked.md`. `state/decisions.md` entry only
if something durable emerges.
