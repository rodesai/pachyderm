# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/ingestion-sessions-wiring` @ `d9258b5` (M1-3 **partial**, owner: worker-1). 161 workspace tests pass (+14 new ingestion-service: 7 integration + 7 trait/types unit). Worker shipped `RecallIngestor` trait + `MockIngestor` + `IngestorState` + `POST /v1/sessions` handler + full test suite behind the trait seam. `opendata-ingest` IS declared in root `[workspace.dependencies]` per the tick-010 unblock decision, but is NOT consumed by `ingestion-service` yet — reason: upstream's `edition = "2024"` requires rustc ≥ 1.85, our `rust-toolchain.toml` is pinned at 1.82. Worker opened a fresh entry in `state/blocked.md` describing the toolchain decision the Orchestrator owes. Partial PR is independently merge-worthy: tests all green, trait seam means the follow-up M1-3b is a single file + single-line swap. Reviewer should confirm: (a) the partial's trait/handler/test code is solid on its own; (b) `opendata-ingest` dep declaration in Cargo.toml doesn't break `cargo check` on 1.82 (it shouldn't, since it's declared but unconsumed).

## Approved (ready to merge)

(none)

## Needs changes

(none)
