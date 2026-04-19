# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/toolchain-bump-185` @ `b5d234f` (M0-7 toolchain bump to 1.88 + edition-2024 workaround removal, owner: worker-1). 161 workspace tests pass (matches baseline). Cargo.lock regenerated; ALL 8 prior `cargo update --precise` workarounds drop out naturally. reqwest 0.11→0.12 (drops the workaround comment), wiremock `=0.6.2`→`0.6` (drops the exact pin), once_cell→std::sync::LazyLock in recall-schema, ci.yml toolchain pin synced. Two clippy 1.85+ lint fixes (needless_lifetimes on CwdGuard, format!-inside-push_str → writeln!) — small, mechanical. **Note for Reviewer**: this PR was completed by worker-1 in the working tree but the agent's API session terminated mid-run before commit; Orchestrator sealed the commit on the worker's branch after verifying cargo check/fmt/clippy/test all green. Worker-1's session artifact at `01JSC6W1TKCBRKNPMQRSXY4VFB` is included in the diff (worker had time to dogfood). The `opendata-ingest` git dep is declared in workspace.deps but unconsumed by any member crate (M1-3b is the wire-up task) — `cargo fetch` does NOT pull it; that's expected per the cargo workspace-deps semantics.

## Approved (ready to merge)

(none)

## Needs changes

(none)
