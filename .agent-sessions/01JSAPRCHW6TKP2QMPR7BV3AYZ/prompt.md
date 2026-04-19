# Prompt

## /loop tick 006 (auto mode continuation)

Parent session `01JSA0RCHW5TKP1QMPR6BV2AYZ` (orchestrator tick 005)
merged wave 4 and assigned wave 5. Wave-5 workers completed; reviewer
tick-005 (`01JSAWRVRE5RKP2MQXY6BV7F6B`) approved all three clean.

This tick: merge wave 5 (with a small state-drift cleanup — a stray
Orchestrator commit accidentally landed on `recall/github-client-debug-redact`
during the wave-5 spawn, resolved in the merge), mark wave-5 `[x]`,
and plan wave 6. **Wave 6 is narrow**: only M0-6 is clearly unblocked;
the M1-3 upstream blocker in `state/blocked.md` gates most remaining
work and needs a human decision before the loop can proceed at full
parallelism.

## Resolved role (§2 selection rule)

`review-queue.md` had three approved entries and nothing `[>]` →
**Orchestrator** merge tick.
