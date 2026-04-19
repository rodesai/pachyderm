# Prompt

## /loop tick 005 (auto mode continuation)

Parent session `01JS8R4RCHW4TKN5QMPR6BV1AX` (orchestrator tick 004)
merged wave 3 and assigned wave 4. Wave-4 workers completed; reviewer
tick-004 (`01JS8WRVRE4RKP1MQXY5BV6F6B`) approved all three — M0-4 and
M3-1 clean, M4-1 approve-with-note (recommend Orchestrator-scheduled
follow-up to redact `token` from `GithubClient`'s `Debug` impl).

This tick: merge wave 4 (with Cargo.toml workspace.members conflict
between M3-1 and M4-1, plus the indexmap + async-compression lockfile
pins M4-1 introduces), schedule M4-1a, split M4-2 into an unblocked
stub (M4-2a) + blocked wiring (M4-2b), and assign wave 5.

## Resolved role (§2 selection rule)

`review-queue.md` had three approved entries and nothing `[>]` →
**Orchestrator** merge tick.
