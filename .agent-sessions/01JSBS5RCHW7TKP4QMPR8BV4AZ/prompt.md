# Prompt

## /loop tick 007

Parent tick `01JSAPRCHW6TKP2QMPR7BV3AYZ` merged wave 5 and ran a narrow
wave 6 (worker-1 on M0-6 only; workers 2/3 idle pending the M1-3
upstream `opendata-ingest` decision). Worker-1 shipped M0-6; Reviewer
tick-006 (`01JSBR4REV6RKP3MQXY7BV8F6B`) approved it clean.

This tick: merge M0-6, mark `[x]`, assign worker-1 to M5-1 (now
unblocked — all its deps M0-3..M0-6 are done), keep workers 2/3 idle.

## Resolved role (§2 selection rule)
`review-queue.md` had one approved entry and nothing `[>]` →
**Orchestrator** merge tick.
