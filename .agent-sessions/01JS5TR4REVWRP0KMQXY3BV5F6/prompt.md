# Initial prompt — Reviewer tick 001

Role: Reviewer for the Recall prototype Phase 1 RLM loop.

Queue (FIFO):

1. `recall/bootstrap-cargo-workspace` @ `111179a` — M0-0 (Cargo workspace + CLAUDE.md, worker-1).
2. `recall/schema-session-v1` @ `1c98a2c` — M0-1 (session.v1.json + fixtures, worker-2).
3. `recall/compose-skeleton` @ `032d96a` — M1-1 (compose + CI stub, worker-3).

For each: inspect the diff, run cargo fmt/clippy/test where applicable,
check task fit, code quality, security, scope fence (no `infra/`, no
`deploy.yml`, no Pulumi, no AWS SDK), and session artifacts per
EXECUTION.md §5.

Decide per branch (approve / request changes / reject). Update
`state/review-queue.md`. Do NOT mark tasks `[x]` in `roadmap.md` — that's
the Orchestrator's job. Do NOT merge. Do NOT amend worker branches.

Write this session's own `.agent-sessions/01JS5TR4REVWRP0KMQXY3BV5F6/`
artifacts and commit the state + artifact changes to `main` in a single
commit.
