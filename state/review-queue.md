# Review queue

## Awaiting review

(none)

## Approved (ready to merge)

(none)

## Needs changes

(none)

## Phase 2 handoff notes (for the Orchestrator tick after M5-3a merges)

When M5-3a merges, EXECUTION.md §7 requires the Orchestrator to open
the Phase 2 handoff PR. Items the handoff PR author should flag:

1. **opendata-vector image publish status** — still unpublished at
   Phase 1 exit (confirmed via direct registry probe in M5-3). Phase 2
   should confirm + wire ECR-backed Fargate for the deployed path.
2. **rustc 1.94 + reqwest 0.12 drift window** — we hold these today;
   Phase 2 needs a drift-handling plan.
3. **CLI↔service types-duplication layering rule** — `cli/src/commands/query.rs`
   redefines `ContextRequest`/`ContextResponse`/`ContextResult` locally
   rather than path-depping query-service. Phase 2 deploy flows
   re-verify the wire contract.
4. **S3 trait split** — `S3ExcerptClient` vs `S3RawClient` per the
   2026-04-20 `decisions.md` rule. Phase 2 embedder impls (Voyage /
   Claude) may surface a third narrow trait under the same pattern.
