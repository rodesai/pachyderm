# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/cli-log` @ `0f1a1e1` (M0-4 `recall log` subcommand, owner: worker-1). Worker-1 reports 9 new tests (4 unit + 5 integration); 65 total workspace tests pass.
- branch `recall/query-service-skeleton` @ `eabfd63` (M3-1 query-service skeleton, owner: worker-2). Worker-2 reports 10 new tests; port 8081 (not 8080 — disjoint from ingestion-service); AuthState debug-scrubbed (proactive fix for the M1-2 non-blocking nit).
- branch `recall/issue-poller` @ `d19418a` (M4-1 GitHub issue poller, owner: worker-3). Worker-3 reports 16 new tests (all wiremock — zero real GH traffic). Merge-time note: reqwest pinned to **0.11** (not 0.12) because reqwest 0.12's transitive graph pulls edition-2024 crates that rustc 1.82 cannot parse; lockfile gains indexmap/async-compression pins too. Also `wiremock = "=0.6.2"` dev-dep for the same reason.

## Approved (ready to merge)

(none)

## Needs changes

(none)
