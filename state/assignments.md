# Active assignments

(none — Phase 1 complete)

**Phase 1 ships.** 40 tasks `[x]`, 394 workspace tests, clippy + fmt
clean. `EXECUTION-PHASE-2.md` landed at `c88cb3e` with the D0–D4
roadmap. A human must start a new `/loop` runner against
`EXECUTION-PHASE-2.md` to begin the Phase 2 loop; **this Phase 1
loop is done** and will not self-schedule another wake.

Two ambiguities worker-1 flagged for Phase 2's first Orchestrator
tick to resolve as `state/decisions.md` entries before D1 lands:
1. Deploy-watching mechanism (gh run list vs webhook vs poll).
2. Rollback semantics: `workflow_dispatch` on older SHA → re-run
   against historical tree, or current tree with older image?
