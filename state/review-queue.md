# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/schema-validator-crate` @ `b1a6438` (M0-2 validator + ULID helper crate, owner: worker-1)
  - Orchestrator pre-flight note: worker-1 self-corrected a bad session ULID (orchestrator brief had 27 chars `01JS6H5WRKR1V2XBNMPQHKYZ3F0`; worker used valid 26-char `01JS6H5WRKR1V2XBNMPQHKYZ3F`).
- branch `recall/ci-vector-tolerance` @ `70a37c6` (M1-1a CI compose-smoke tolerance, owner: worker-2)
  - **Orchestrator pre-flight note (blocking):** orchestrator brief supplied a 27-char session_id `01JS6H6WRKR2D3PNQRJMYZ4F0G1`; worker honored the literal. It fails the newly-landed schemas/session.v1.json ULID pattern. Reviewer should request changes or approve-with-note; Orchestrator will fix via directory rename on merge if reviewer approves.
- branch `recall/ingestion-service-skeleton` @ `8970172` (M1-2 ingestion-service skeleton, owner: worker-3)
  - Same ULID length issue as M1-1a: orchestrator brief supplied a 27-char `01JS6H7WRKR3E4QPRSKNZA5G1H2`; worker honored the literal. Same mitigation plan.
  - Worker flagged two additional dep-pinning fixups in Cargo.lock (axum-test@16 not 17 for axum 0.7 compatibility; rustc-1.82-friendly pins for time/reserve-port/idna_adapter). Reviewer should sanity-check these.

## Needs changes

(none)
