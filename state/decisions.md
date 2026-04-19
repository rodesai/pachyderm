# Architectural decisions

Append-only log. Newest at the bottom. Each entry:

```
## YYYY-MM-DD: <title>
**Context:** …
**Decision:** …
**Consequences:** …
```

## 2026-04-19: Split M0 into workspace bootstrap + schema before CLI subcommands
**Context:** The EXECUTION.md §6 bootstrap roadmap lists five M0 tasks
(schema+validator, init, log, summarize, link-commits) but no explicit
"create the Cargo workspace and `CLAUDE.md`" task. All five downstream
tasks need both to exist, so without a dedicated prereq the first
worker to pick up any M0 task ends up doing the bootstrap work as a
side effect — which makes the PR sprawl and contradicts the
one-concern-per-PR rule (EXECUTION.md §0).
**Decision:** Insert **M0-0** (Cargo workspace manifest + `CLAUDE.md`
conventions mirroring opendata's Rust style, per `PLAN.md` §8 and §3.7)
as an explicit task; also split the original M0-1 into M0-1 (pure JSON
schema + fixtures, no Rust code — parallelizable) and M0-2 (validator
crate + ULID helper, depends on M0-0 + M0-1). Renumber the remaining
init/log/summarize/link-commits tasks as M0-3 … M0-6.
**Consequences:** Three first-wave tasks (M0-0, M0-1, M1-1) are all
Rust-independent or workspace-defining, so workers 1/2/3 can run
concurrently on PR #1 without stepping on each other. Slightly
diverges from the verbatim M0 list in EXECUTION.md §6 — the prompt
explicitly allows the Orchestrator to refine on first tick, so this is
within scope.

## 2026-04-19: Phase 1 is compose-only, no cloud anywhere
**Context:** EXECUTION.md §0 and §4.5, and `PLAN.md` §5 and §6 both
stress that Phase 1 produces a working local compose stack and
**nothing** AWS-shaped. Worker drift toward "while I'm here I'll add a
Pulumi file" is a predictable failure mode.
**Decision:** Workers are instructed (via their task prompts and via
this entry) that any PR adding `infra/`, `deploy.yml`, Pulumi code, or
AWS SDK deps must be rejected by the Reviewer and the task flagged in
`blocked.md` for Orchestrator rescoping. Phase 2 is a separate loop
with `EXECUTION-PHASE-2.md`; it is out of scope here.
**Consequences:** Enforced at review time, not just at plan time. If a
task description ever seems to require cloud work, that's a bug in
this roadmap and belongs in `blocked.md`.
